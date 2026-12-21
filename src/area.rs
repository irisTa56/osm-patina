//! The area a map is built for, which the extract is cut to.

use std::fs;
use std::io;
use std::path::Path;

use geojson::{Feature, Geometry};

/// The area of one municipality, as the polygon osmium assembled its
/// boundary into.
#[derive(Debug)]
pub(crate) struct Area {
    /// The polygon, as the feature osmium reads it from.
    boundary: Feature,
}

impl Area {
    pub(crate) fn new(boundary: Geometry) -> Self {
        Self {
            boundary: Feature::from(boundary),
        }
    }

    /// Writes the area to `path` as a `GeoJSON` feature, which `osmium extract`
    /// takes as the polygon to cut to.
    ///
    /// # Errors
    ///
    /// Returns the error of writing the file.
    pub(crate) fn write(&self, path: &Path) -> io::Result<()> {
        fs::write(path, self.boundary.to_string())
    }
}
