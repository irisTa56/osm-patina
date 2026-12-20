//! The regional extract a map is built from, read by running osmium.

use std::path::PathBuf;
use std::process::Command;

use quick_xml::DeError;

use crate::boundaries::Boundaries;

/// A regional extract on disk, in a format osmium reads.
#[derive(Debug)]
pub(crate) struct Extract {
    path: PathBuf,
}

/// Why nothing can be read from an extract.
#[derive(Debug, thiserror::Error)]
pub(crate) enum ExtractError {
    #[error("osmium, which `mise install` installs, cannot be run: {0}")]
    OsmiumNotRun(std::io::Error),
    #[error("osmium failed: {stderr}")]
    OsmiumFailed { stderr: String },
    #[error("what osmium wrote cannot be read: {0}")]
    OutputUnreadable(DeError),
}

impl Extract {
    pub(crate) fn new(path: PathBuf) -> Self {
        Self { path }
    }

    /// Reads the administrative boundaries the extract holds.
    ///
    /// # Errors
    ///
    /// Returns [`ExtractError::OsmiumNotRun`] where osmium does not start,
    /// [`ExtractError::OsmiumFailed`] where it cannot read the extract, and
    /// [`ExtractError::OutputUnreadable`] where what it writes is not OSM XML.
    pub(crate) fn boundaries(&self) -> Result<Boundaries, ExtractError> {
        // `-R` leaves out the ways and nodes the relations refer to.
        let output = Command::new("osmium")
            .args(["tags-filter", "--no-progress", "-R", "-f", "osm"])
            .arg(&self.path)
            .arg("r/boundary=administrative")
            .output()
            .map_err(ExtractError::OsmiumNotRun)?;
        // osmium may have written a document with nothing in it before it fails.
        if !output.status.success() {
            return Err(ExtractError::OsmiumFailed {
                stderr: String::from_utf8_lossy(&output.stderr).trim().to_owned(),
            });
        }
        Boundaries::from_xml(&output.stdout).map_err(ExtractError::OutputUnreadable)
    }
}
