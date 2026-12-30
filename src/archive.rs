//! The archive of vector tiles the map is drawn from, built by running
//! tylertoo.

use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::Deserialize;
use tempfile::TempDir;

use crate::geoparquet::GeoParquet;
use crate::messages::tell;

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
    #[error("tylertoo's report cannot be read: {0}")]
    ReportUnreadable(std::io::Error),
}

/// What tylertoo reports of a build, less what is not read here.
#[derive(Debug, Deserialize)]
struct Report {
    export: Export,
}

/// What tylertoo did to features as it put them into tiles, counted once for
/// each tile it did it in. The settings give it no reason to do either.
#[derive(Debug, Deserialize)]
struct Export {
    merged_features: u64,
    /// Left out of a tile for its size.
    valve_dropped_features: u64,
}

impl Report {
    fn read(path: &Path) -> Result<Self, ArchiveError> {
        let report = fs::read(path).map_err(ArchiveError::ReportUnreadable)?;
        serde_json::from_slice(&report)
            .map_err(|error| ArchiveError::ReportUnreadable(error.into()))
    }

    /// Warns of what the settings are there to prevent.
    fn warn(&self) {
        let Export {
            merged_features,
            valve_dropped_features,
        } = self.export;
        if merged_features > 0 {
            tell(format_args!(
                "warning: tylertoo merged features {merged_features} times, \
                 counting each tile, so some are not drawn by their own dates"
            ));
        }
        if valve_dropped_features > 0 {
            tell(format_args!(
                "warning: tylertoo left features out for a tile's size \
                 {valve_dropped_features} times, counting each tile, whatever their age"
            ));
        }
    }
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
    /// any there. Warns where tylertoo reports that it merged features, or left
    /// some out for the size of a tile.
    ///
    /// # Errors
    ///
    /// Returns [`ArchiveError::TylertooNotRun`] or
    /// [`ArchiveError::TylertooFailed`] where tylertoo does not build it,
    /// [`ArchiveError::ReportUnreadable`] where its report lacks what is read
    /// here, and [`ArchiveError::Unwritable`] where the archive cannot be moved
    /// to its path.
    pub(crate) fn build(self, features: &GeoParquet) -> Result<(), ArchiveError> {
        let built = self.scratch.path().join("features.pmtiles");
        let report = self.scratch.path().join("report.json");
        let mut args = vec![OsStr::new("tiles"), OsStr::new("--quiet")];
        args.extend(SETTINGS.iter().map(OsStr::new));
        args.extend([
            OsStr::new("--report"),
            report.as_os_str(),
            features.path().as_os_str(),
            built.as_os_str(),
        ]);
        tylertoo(&args)?;
        Report::read(&report)?.warn();
        fs::rename(&built, &self.path).map_err(|source| ArchiveError::Unwritable {
            path: self.path,
            source,
        })
    }
}

/// Runs tylertoo with `args`. What it says where it succeeds, such as a
/// warning, is passed on.
fn tylertoo(args: &[&OsStr]) -> Result<(), ArchiveError> {
    let output = Command::new("tylertoo")
        .args(args)
        .output()
        .map_err(ArchiveError::TylertooNotRun)?;
    let stderr = String::from_utf8_lossy(&output.stderr);
    if !output.status.success() {
        return Err(ArchiveError::TylertooFailed {
            stderr: stderr.trim().to_owned(),
        });
    }
    for line in stderr.lines() {
        tell(line);
    }
    Ok(())
}
