//! OSM Patina builds the OpenStreetMap features of chosen municipalities into
//! a map coloured by how long each has gone without an edit.

mod archive;
mod area;
mod boundaries;
mod extract;
mod feature;
mod geoparquet;
mod messages;
mod municipality_list;
mod object;
mod rules;

use std::fmt::{self, Display, Formatter};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Args, Parser, Subcommand};

use crate::archive::{Archive, ArchiveError, CLOSEST_ZOOM};
use crate::area::{Area, AreaError};
use crate::boundaries::{Refusal, SharedName};
use crate::extract::{Cut, Extract, ExtractError};
use crate::geoparquet::{GeoParquet, GeoParquetWriter, WriteError};
use crate::messages::tell;
use crate::municipality_list::{ListError, Municipality, MunicipalityList};
use crate::rules::{Rules, RulesError};

/// Shows where OpenStreetMap features have gone longest without an edit.
#[derive(Debug, Parser)]
#[command(version)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    Build(Build),
}

/// Builds the map of the municipalities listed into an archive of vector tiles.
#[derive(Debug, Args)]
struct Build {
    /// The regional extract to build from, such as one Geofabrik publishes
    #[arg(long, value_name = "FILE")]
    extract: PathBuf,
    /// The file listing the municipalities to build
    ///
    /// One a line, each by the name of its boundary or as `relation/<id>`,
    /// the boundary relation's id as in its URL on openstreetmap.org. Blank
    /// lines and lines that start with `#` are skipped.
    #[arg(long, value_name = "FILE")]
    municipalities: PathBuf,
    /// The file of the rules that say which features the map holds, as TOML
    #[arg(long, value_name = "FILE", default_value = "osm-feature-rules.toml")]
    rules: PathBuf,
    /// The archive to write the map's vector tiles to, as `PMTiles`
    #[arg(long, value_name = "FILE")]
    output: PathBuf,
}

/// How many features are read between one line that says how far the build has
/// come and the next, a few seconds apart.
const READ_REPORTED: u64 = 1_000_000;

/// Why no map is built.
#[derive(Debug, thiserror::Error)]
enum BuildError {
    #[error(transparent)]
    List(#[from] ListError),
    #[error(transparent)]
    Rules(#[from] RulesError),
    #[error(transparent)]
    Extract(#[from] ExtractError),
    #[error("{}", unmatched(extract, lacking, shared_names))]
    Unmatched {
        extract: PathBuf,
        lacking: Vec<Municipality>,
        shared_names: Vec<SharedName>,
    },
    #[error("osmium cannot assemble the boundary of: {}", joined(.0))]
    Incomplete(Vec<Municipality>),
    #[error(transparent)]
    Area(#[from] AreaError),
    #[error(transparent)]
    Write(#[from] WriteError),
    #[error("no feature is left to build the map from\n{0}")]
    NoFeature(LeftOut),
    #[error(transparent)]
    Archive(#[from] ArchiveError),
}

/// How many features of the cut the map does not hold, by why.
#[derive(Debug, Default)]
struct LeftOut {
    outside: u64,
    not_included: u64,
    excluded: u64,
    geometry_errors: usize,
}

impl Display for LeftOut {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        let Self {
            outside,
            not_included,
            excluded,
            geometry_errors,
        } = self;
        write!(
            f,
            "left out {outside} features with no node in the area\n\
             left out {not_included} features the rules do not include\n\
             left out {excluded} features the rules exclude\n\
             osmium left out {geometry_errors} objects with geometry errors"
        )
    }
}

/// Says, for each municipality that does not match one boundary of the extract
/// alone, whether it matches none or several.
fn unmatched(extract: &Path, lacking: &[Municipality], shared_names: &[SharedName]) -> String {
    let mut problems = Vec::new();
    if !lacking.is_empty() {
        problems.push(format!(
            "{} holds no administrative boundary for: {}",
            extract.display(),
            joined(lacking)
        ));
    }
    problems.extend(shared_names.iter().map(ToString::to_string));
    problems.join("\n")
}

/// Writes municipalities as the list names them, separated by commas.
fn joined(municipalities: &[Municipality]) -> String {
    let municipalities: Vec<String> = municipalities.iter().map(ToString::to_string).collect();
    municipalities.join(", ")
}

/// Writes the features of `cut` the map holds to a file, and counts those
/// it does not.
fn write_features(
    cut: &Cut,
    area: &Area,
    rules: &Rules,
) -> Result<(GeoParquet, LeftOut), BuildError> {
    let mut writer = GeoParquetWriter::default();
    let mut left_out = LeftOut::default();
    let mut features = cut.features(rules)?;
    for (read, feature) in (1_u64..).zip(&mut features) {
        let feature = feature?;
        if read.is_multiple_of(READ_REPORTED) {
            tell(format_args!("  {read} read"));
        }
        if !area.reaches(&feature) {
            left_out.outside += 1;
        } else if !rules.include(&feature) {
            left_out.not_included += 1;
        } else if rules.exclude(&feature) {
            left_out.excluded += 1;
        } else {
            writer.add(&feature)?;
        }
    }
    left_out.geometry_errors = features.geometry_errors();
    Ok((writer.finish()?, left_out))
}

impl Build {
    fn run(&self) -> Result<(), BuildError> {
        let list = MunicipalityList::read(&self.municipalities)?;
        let rules = Rules::read(&self.rules)?;
        let extract = Extract::new(self.extract.clone());
        tell("reading the boundaries of the municipalities");
        let area = self.area(&extract, &list)?;
        let archive = Archive::create(&self.output)?;
        tell("cutting the extract to the municipalities");
        let cut = extract.cut(&area)?;
        tell("reading the features of the municipalities");
        let (features, left_out) = write_features(&cut, &area, &rules)?;
        if features.features() == 0 {
            return Err(BuildError::NoFeature(left_out));
        }
        tell("building the tiles");
        let archive = archive.build(&features)?;
        tell(format_args!("reading zoom {CLOSEST_ZOOM} back"));
        let missing = archive.missing(&features)?;
        archive.publish()?;
        for object in missing.objects() {
            tell(format_args!("zoom {CLOSEST_ZOOM} lacks {object}"));
        }
        tell(left_out);
        tell(format_args!(
            "wrote {} features to {}",
            features.features(),
            self.output.display()
        ));
        tell(missing);
        Ok(())
    }

    /// The area the municipalities listed cover together.
    fn area(&self, extract: &Extract, list: &MunicipalityList) -> Result<Area, BuildError> {
        let held = extract.boundaries()?;
        let boundaries = held.check(list).map_err(|refusal| match refusal {
            Refusal::Unmatched {
                lacking,
                shared_names,
            } => BuildError::Unmatched {
                extract: self.extract.clone(),
                lacking: lacking.into_iter().cloned().collect(),
                shared_names,
            },
            Refusal::Incomplete(incomplete) => {
                BuildError::Incomplete(incomplete.into_iter().cloned().collect())
            }
        })?;
        Ok(Area::merge(&boundaries)?)
    }
}

fn main() -> ExitCode {
    let result = match Cli::parse().command {
        Command::Build(build) => build.run(),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            tell(error);
            ExitCode::FAILURE
        }
    }
}
