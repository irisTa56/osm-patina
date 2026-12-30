//! The regional extract a map is built from, read by running osmium.

use std::ffi::OsStr;
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Lines};
use std::path::PathBuf;
use std::process::{Child, ChildStdout, Command, ExitStatus, Stdio};

use geojson::JsonValue;
use tempfile::TempDir;

use crate::area::Area;
use crate::boundaries::{Boundaries, ReadError};
use crate::feature::{Feature, FeatureError};
use crate::messages::tell;
use crate::rules::Rules;

/// A regional extract on disk, in a format osmium reads.
#[derive(Debug)]
pub(crate) struct Extract {
    path: PathBuf,
}

/// Why nothing can be read from an extract.
#[derive(Debug, thiserror::Error)]
pub(crate) enum ExtractError {
    #[error("a directory for osmium's files cannot be made: {0}")]
    NoScratch(std::io::Error),
    #[error("osmium, which `mise install` installs, cannot be run: {0}")]
    OsmiumNotRun(std::io::Error),
    #[error("osmium failed ({status}): {stderr}")]
    OsmiumFailed { status: ExitStatus, stderr: String },
    #[error("what osmium wrote cannot be read: {0}")]
    OutputUnreadable(ReadError),
    #[error("the area to cut to cannot be written for osmium: {0}")]
    AreaUnwritable(std::io::Error),
    #[error("the configuration of the export cannot be written for osmium: {0}")]
    ConfigUnwritable(std::io::Error),
    #[error("osmium exported a line that is not a feature: {0}")]
    FeatureUnreadable(#[from] FeatureError),
    #[error("osmium's export cannot be read: {0}")]
    ExportUnreadable(std::io::Error),
}

impl Extract {
    pub(crate) fn new(path: PathBuf) -> Self {
        Self { path }
    }

    /// Reads the administrative boundaries the extract holds, and which of
    /// them osmium can assemble into an area from it.
    ///
    /// # Errors
    ///
    /// Returns [`ExtractError::NoScratch`] where no directory can be made for
    /// osmium to write the boundaries to, [`ExtractError::OsmiumNotRun`] where
    /// osmium does not start, [`ExtractError::OsmiumFailed`] where it cannot
    /// read the extract, and [`ExtractError::OutputUnreadable`] where what it
    /// writes is not what was asked for.
    pub(crate) fn boundaries(&self) -> Result<Boundaries, ExtractError> {
        let scratch = tempfile::tempdir().map_err(ExtractError::NoScratch)?;
        let file = scratch.path().join("boundaries.osm.pbf");
        // Without `-R`, the ways and nodes the boundaries are drawn with come
        // too, and osmium writes those the extract holds without failing on
        // those it lacks, unlike `osmium getid -r`, which exits as it does on
        // an error.
        osmium(&[
            OsStr::new("tags-filter"),
            OsStr::new("--no-progress"),
            OsStr::new("--output"),
            file.as_os_str(),
            self.path.as_os_str(),
            OsStr::new("r/boundary=administrative"),
        ])?;
        // `-R` leaves out the ways and nodes, which the relations' members
        // name.
        let relations = osmium(&[
            OsStr::new("tags-filter"),
            OsStr::new("--no-progress"),
            OsStr::new("-R"),
            OsStr::new("-f"),
            OsStr::new("osm"),
            file.as_os_str(),
            OsStr::new("r/boundary=administrative"),
        ])?;
        // osmium writes no area for a relation it cannot assemble, such as
        // one that lacks a way or whose ways do not close a ring:
        // https://docs.osmcode.org/osmium/latest/osmium-export.html
        let areas = osmium(&[
            OsStr::new("export"),
            OsStr::new("--no-progress"),
            OsStr::new("--geometry-types=polygon"),
            OsStr::new("--attributes=type,id"),
            OsStr::new("-f"),
            OsStr::new("geojson"),
            file.as_os_str(),
        ])?;
        Boundaries::read(&relations, &areas).map_err(ExtractError::OutputUnreadable)
    }

    /// Cuts the extract to `area`, keeping each node inside it, and whole
    /// each way with a node inside it and each multipolygon with a member
    /// inside it. The cut then also holds tagged nodes and ways that lie
    /// outside `area`, which [`Area::reaches`] tells from the rest.
    ///
    /// # Errors
    ///
    /// Returns [`ExtractError::NoScratch`] where no directory can be made for
    /// the cut, [`ExtractError::AreaUnwritable`] where the area cannot be
    /// written there, and [`ExtractError::OsmiumNotRun`] or
    /// [`ExtractError::OsmiumFailed`] where osmium does not cut it.
    pub(crate) fn cut(&self, area: &Area) -> Result<Cut, ExtractError> {
        let scratch = tempfile::tempdir().map_err(ExtractError::NoScratch)?;
        let polygon = scratch.path().join("area.geojson");
        area.write(&polygon).map_err(ExtractError::AreaUnwritable)?;
        let file = scratch.path().join("cut.osm.pbf");
        // `smart` completes the multipolygons the area reaches into, which the
        // default `complete_ways` leaves without the ways outside it, so that
        // osmium assembles them whole:
        // https://docs.osmcode.org/osmium/latest/osmium-extract.html
        osmium(&[
            OsStr::new("extract"),
            OsStr::new("--no-progress"),
            OsStr::new("--strategy=smart"),
            OsStr::new("--polygon"),
            polygon.as_os_str(),
            OsStr::new("--output"),
            file.as_os_str(),
            self.path.as_os_str(),
        ])?;
        Ok(Cut { scratch, file })
    }
}

/// The part of an extract cut to an area, kept in a directory of its own
/// until it is dropped.
#[derive(Debug)]
pub(crate) struct Cut {
    scratch: TempDir,
    file: PathBuf,
}

impl Cut {
    /// Starts osmium exporting the features of the cut, each closed way as the
    /// line or the area `rules` take it for, which the returned iterator reads
    /// as osmium writes them. Features the rules do not include, or exclude, come
    /// too.
    ///
    /// # Errors
    ///
    /// Returns [`ExtractError::ConfigUnwritable`] where what the rules say
    /// cannot be written for osmium, [`ExtractError::NoScratch`] where no file
    /// can be made for what osmium says, and [`ExtractError::OsmiumNotRun`]
    /// where osmium does not start.
    pub(crate) fn features(&self, rules: &Rules) -> Result<Features, ExtractError> {
        let config = self.scratch.path().join("export.json");
        fs::write(&config, JsonValue::from(rules.export_config()).to_string())
            .map_err(ExtractError::ConfigUnwritable)?;
        // A file rather than a pipe, which osmium could fill while the export
        // is read, and then wait on.
        let stderr = self.scratch.path().join("export.stderr");
        let mut child = Command::new("osmium")
            .args([
                OsStr::new("export"),
                OsStr::new("--no-progress"),
                OsStr::new("--show-errors"),
                OsStr::new("--config"),
                config.as_os_str(),
                OsStr::new("--attributes=type,id,version,timestamp"),
                OsStr::new("--format-option=print_record_separator=false"),
                OsStr::new("-f"),
                OsStr::new("geojsonseq"),
                self.file.as_os_str(),
            ])
            .stdout(Stdio::piped())
            .stderr(File::create(&stderr).map_err(ExtractError::NoScratch)?)
            .spawn()
            .map_err(ExtractError::OsmiumNotRun)?;
        let stdout = child.stdout.take().expect("osmium's output is piped");
        Ok(Features {
            child,
            lines: Some(BufReader::new(stdout).lines()),
            stderr,
            geometry_errors: 0,
        })
    }
}

/// The features osmium exports from a cut, as it writes them.
#[derive(Debug)]
pub(crate) struct Features {
    child: Child,
    /// `None` once osmium's output has been read to its end.
    lines: Option<Lines<BufReader<ChildStdout>>>,
    stderr: PathBuf,
    /// Counted once osmium's output has been read to its end.
    geometry_errors: usize,
}

/// How the line starts that osmium writes, with `--show-errors`, for an object
/// it leaves out because its geometry is not valid. The line does not say which
/// object that is.
const GEOMETRY_ERROR: &str = "Geometry error: ";

impl Iterator for Features {
    type Item = Result<Feature, ExtractError>;

    /// The next feature, and once osmium's output ends, whether osmium failed.
    fn next(&mut self) -> Option<Self::Item> {
        let lines = self.lines.as_mut()?;
        match lines.next() {
            Some(Ok(line)) => {
                Some(Feature::from_geojson(&line).map_err(|error| self.unreadable(error)))
            }
            Some(Err(error)) => {
                self.lines = None;
                Some(Err(ExtractError::ExportUnreadable(error)))
            }
            None => {
                self.lines = None;
                self.exit().err().map(Err)
            }
        }
    }
}

impl Features {
    /// How many objects osmium reported leaving out because their geometry is
    /// not valid, such as a building whose outline crosses itself, whether or
    /// not the rules include them. It is 0 until the last feature has been read.
    ///
    /// osmium leaves out others without reporting them, such as a multipolygon
    /// with no way among its members.
    pub(crate) fn geometry_errors(&self) -> usize {
        self.geometry_errors
    }

    /// Why the line just read gives no feature, which `error` says, unless it is
    /// the last and osmium failed: killed as it writes, osmium leaves a line
    /// unfinished.
    fn unreadable(&mut self, error: FeatureError) -> ExtractError {
        let ended = self
            .lines
            .as_mut()
            .is_none_or(|lines| lines.next().is_none());
        if ended {
            self.lines = None;
            if let Err(failed) = self.exit() {
                return failed;
            }
        }
        error.into()
    }

    /// Waits for osmium, and counts the geometry errors it reported. What else
    /// it said is returned where it failed, and passed on where it succeeded.
    fn exit(&mut self) -> Result<(), ExtractError> {
        let status = self.child.wait().map_err(ExtractError::OsmiumNotRun)?;
        let stderr = fs::read(&self.stderr).map_err(ExtractError::ExportUnreadable)?;
        let stderr = String::from_utf8_lossy(&stderr);
        let (errors, rest): (Vec<&str>, Vec<&str>) = stderr
            .lines()
            .partition(|line| line.starts_with(GEOMETRY_ERROR));
        self.geometry_errors = errors.len();
        if status.success() {
            for line in rest {
                tell(line);
            }
            return Ok(());
        }
        Err(ExtractError::OsmiumFailed {
            status,
            stderr: rest.join("\n").trim().to_owned(),
        })
    }
}

/// Runs osmium with `args`, and returns what it wrote to its standard output.
/// What it says where it succeeds, such as a warning, is passed on.
fn osmium(args: &[&OsStr]) -> Result<Vec<u8>, ExtractError> {
    let output = Command::new("osmium")
        .args(args)
        .output()
        .map_err(ExtractError::OsmiumNotRun)?;
    // osmium may have written a document with nothing in it before it fails.
    if !output.status.success() {
        return Err(ExtractError::OsmiumFailed {
            status: output.status,
            stderr: String::from_utf8_lossy(&output.stderr).trim().to_owned(),
        });
    }
    for line in String::from_utf8_lossy(&output.stderr).lines() {
        tell(line);
    }
    Ok(output.stdout)
}
