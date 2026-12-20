//! OSM Patina builds the OpenStreetMap features of chosen municipalities into
//! a map coloured by how long each has gone without an edit.

mod boundaries;
mod extract;
mod municipality_list;

use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Args, Parser, Subcommand};

use crate::extract::{Extract, ExtractError};
use crate::municipality_list::{ListError, MunicipalityList};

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
    #[error("{} holds no administrative boundary of these ids: {}", extract.display(), relations(ids))]
    IdsLacking { extract: PathBuf, ids: Vec<u64> },
    #[error("osm-patina cannot build an archive yet")]
    NotYet,
}

/// Writes relation ids as a municipality list does.
fn relations(ids: &[u64]) -> String {
    let relations: Vec<String> = ids.iter().map(|id| format!("relation/{id}")).collect();
    relations.join(", ")
}

impl Build {
    fn run(&self) -> Result<(), BuildError> {
        let list = MunicipalityList::read(&self.municipalities)?;
        let boundaries = Extract::new(self.extract.clone()).boundaries()?;
        let ids = boundaries.ids_lacking(&list);
        if !ids.is_empty() {
            return Err(BuildError::IdsLacking {
                extract: self.extract.clone(),
                ids,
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
