//! OSM Patina builds the OpenStreetMap features of chosen municipalities into
//! a map coloured by how long each has gone without an edit.

mod boundaries;
mod extract;
mod municipality_list;

use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Args, Parser, Subcommand};

use crate::extract::{Extract, ExtractError};
use crate::municipality_list::{ListError, Municipality, MunicipalityList};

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
}

/// Why no archive is built.
#[derive(Debug, thiserror::Error)]
enum BuildError {
    #[error(transparent)]
    List(#[from] ListError),
    #[error(transparent)]
    Extract(#[from] ExtractError),
    #[error("{} holds no administrative boundary for: {}", extract.display(), comma_separated(municipalities))]
    Lacking {
        extract: PathBuf,
        municipalities: Vec<Municipality>,
    },
    #[error("osm-patina cannot build an archive yet")]
    NotYet,
}

fn comma_separated(municipalities: &[Municipality]) -> String {
    let written: Vec<String> = municipalities.iter().map(ToString::to_string).collect();
    written.join(", ")
}

impl Build {
    fn run(&self) -> Result<(), BuildError> {
        let list = MunicipalityList::read(&self.municipalities)?;
        let boundaries = Extract::new(self.extract.clone()).boundaries()?;
        let lacking = boundaries.lacking(&list);
        if !lacking.is_empty() {
            return Err(BuildError::Lacking {
                extract: self.extract.clone(),
                municipalities: lacking.into_iter().cloned().collect(),
            });
        }
        Err(BuildError::NotYet)
    }
}

fn main() -> ExitCode {
    let result = match Cli::parse().command {
        Command::Build(build) => build.run(),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
