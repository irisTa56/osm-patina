//! The archive of vector tiles the map is drawn from, built by running
//! tylertoo.

use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use tempfile::TempDir;

use crate::geoparquet::GeoParquet;

/// How tylertoo builds the tiles.
///
/// Its defaults thin and join features in ways that `dev/decisions/0013` turns
/// down, so each is set here, and `dev/decisions/0012` sets the zooms and the
/// grid.
const SETTINGS: &[&str] = &[
    "--min-zoom=10",
    "--max-zoom=16",
    // Steps to a side of a tile, finer than OSM's coordinates at zoom 16.
    "--extent=65536",
    // A line keeps the vertices that lie almost on the line between their
    // neighbours at zoom 16 too.
    "--max-zoom-simplify-factor=0",
    // Each feature stays one object, coloured by its own date.
    "--no-coalesce-lines",
    // Lines and areas are thinned where they are dense, as points are, and an
    // area too small to show is left out rather than drawn as a square.
    "--no-collapse",
    "--polygon-thinning=1",
    "--drop-lines",
    "--drop-polygons",
    "--drop-rate=1.65",
    // No tile loses features for its size, which would pick them by something
    // other than their age.
    "--max-tile-size=0",
    "--max-compressed-tile-size=0",
    "--size-valve=drop",
    // By default the layer takes the name of the file the features are in.
    "--layer-name=features",
];

/// An archive to be built at a path, which holds what it held before until
/// the new one is whole.
#[derive(Debug)]
pub(crate) struct Archive {
    path: PathBuf,
    /// Where tylertoo writes, beside `path`, so that moving the archive there
    /// is a rename.
    scratch: TempDir,
}

/// Why no archive is built.
#[derive(Debug, thiserror::Error)]
pub(crate) enum ArchiveError {
    #[error("{} cannot be written: {source}", path.display())]
    Unwritable {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("tylertoo, which `mise install` installs, cannot be run: {0}")]
    TylertooNotRun(std::io::Error),
    #[error("tylertoo failed: {stderr}")]
    TylertooFailed { stderr: String },
}

impl Archive {
    /// Checks that an archive can be built at `path`, before the work that
    /// leads up to building it.
    ///
    /// # Errors
    ///
    /// Returns [`ArchiveError::Unwritable`] where nothing can be written to
    /// the directory of `path`, and [`ArchiveError::TylertooNotRun`] or
    /// [`ArchiveError::TylertooFailed`] where tylertoo does not run.
    pub(crate) fn create(path: &Path) -> Result<Self, ArchiveError> {
        let directory = match path.parent() {
            Some(parent) if !parent.as_os_str().is_empty() => parent,
            _ => Path::new("."),
        };
        let scratch = tempfile::Builder::new()
            .prefix(".osm-patina-")
            .tempdir_in(directory)
            .map_err(|source| ArchiveError::Unwritable {
                path: path.to_path_buf(),
                source,
            })?;
        tylertoo(&[OsStr::new("--version")])?;
        Ok(Self {
            path: path.to_path_buf(),
            scratch,
        })
    }

    /// Builds the archive from `features`, and moves it to its path, replacing
    /// any there.
    ///
    /// # Errors
    ///
    /// Returns [`ArchiveError::TylertooNotRun`] or
    /// [`ArchiveError::TylertooFailed`] where tylertoo does not build it, and
    /// [`ArchiveError::Unwritable`] where it cannot be moved to its path.
    pub(crate) fn build(self, features: &GeoParquet) -> Result<(), ArchiveError> {
        let built = self.scratch.path().join("features.pmtiles");
        let mut args = vec![OsStr::new("tiles"), OsStr::new("--quiet")];
        args.extend(SETTINGS.iter().map(OsStr::new));
        args.extend([features.path().as_os_str(), built.as_os_str()]);
        tylertoo(&args)?;
        fs::rename(&built, &self.path).map_err(|source| ArchiveError::Unwritable {
            path: self.path,
            source,
        })
    }
}

/// Runs tylertoo with `args`.
fn tylertoo(args: &[&OsStr]) -> Result<(), ArchiveError> {
    let output = Command::new("tylertoo")
        .args(args)
        .output()
        .map_err(ArchiveError::TylertooNotRun)?;
    if output.status.success() {
        return Ok(());
    }
    Err(ArchiveError::TylertooFailed {
        stderr: String::from_utf8_lossy(&output.stderr).trim().to_owned(),
    })
}
