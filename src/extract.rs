//! The regional extract a map is built from, read by running osmium.

use std::ffi::OsStr;
use std::path::PathBuf;
use std::process::Command;

use crate::boundaries::{Boundaries, ReadError};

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
    #[error("osmium failed: {stderr}")]
    OsmiumFailed { stderr: String },
    #[error("what osmium wrote cannot be read: {0}")]
    OutputUnreadable(ReadError),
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
}

/// Runs osmium with `args`, and returns what it wrote to its standard output.
fn osmium(args: &[&OsStr]) -> Result<Vec<u8>, ExtractError> {
    let output = Command::new("osmium")
        .args(args)
        .output()
        .map_err(ExtractError::OsmiumNotRun)?;
    // osmium may have written a document with nothing in it before it fails.
    if !output.status.success() {
        return Err(ExtractError::OsmiumFailed {
            stderr: String::from_utf8_lossy(&output.stderr).trim().to_owned(),
        });
    }
    Ok(output.stdout)
}
