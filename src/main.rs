//! OSM Patina builds the OpenStreetMap features of chosen municipalities into
//! a map coloured by how long each has gone without an edit.

mod municipality_list;

use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Args, Parser, Subcommand};

use crate::municipality_list::MunicipalityList;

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
    /// The file listing the municipalities to build
    ///
    /// One a line, each by the name of its boundary or as `relation/<id>`,
    /// the boundary relation's id as in its URL on openstreetmap.org. Blank
    /// lines and lines that start with `#` are skipped.
    #[arg(long, value_name = "FILE")]
    municipalities: PathBuf,
}

impl Build {
    fn run(&self) -> ExitCode {
        match MunicipalityList::read(&self.municipalities) {
            Ok(_) => {
                eprintln!("osm-patina cannot build an archive yet");
                ExitCode::FAILURE
            }
            Err(error) => {
                eprintln!("{error}");
                ExitCode::FAILURE
            }
        }
    }
}

fn main() -> ExitCode {
    match Cli::parse().command {
        Command::Build(build) => build.run(),
    }
}
