//! The area a map is built for, which the extract is cut to.

use std::fs;
use std::io;
use std::path::Path;

use geo::unary_union;
use geo_types::MultiPolygon;
use geojson::{Feature, Geometry};

/// The area of the municipalities a map is built for.
#[derive(Debug)]
pub(crate) struct Area {
    /// The municipalities' boundaries merged into one, since `osmium extract`
    /// loses objects where the polygons it is given overlap.
    union: MultiPolygon,
}

/// Why no area can be made of the municipalities' boundaries.
#[derive(Debug, thiserror::Error)]
#[error("a boundary osmium assembled is no polygon: {0}")]
pub(crate) struct AreaError(geojson::Error);

impl Area {
    /// Merges the boundaries of municipalities, as osmium assembled them,
    /// whether they touch, overlap, or lie apart.
    ///
    /// # Errors
    ///
    /// Returns [`AreaError`] where a boundary is not a multipolygon, the one
    /// kind of geometry osmium writes an area as.
    pub(crate) fn merge(boundaries: &[&Geometry]) -> Result<Self, AreaError> {
        let boundaries = boundaries
            .iter()
            .map(|&boundary| MultiPolygon::try_from(boundary.clone()))
            .collect::<Result<Vec<_>, _>>()
            .map_err(AreaError)?;
        Ok(Self {
            union: unary_union(&boundaries),
        })
    }

    /// Writes the area to `path` as a `GeoJSON` feature, which `osmium extract`
    /// takes as the polygon to cut to.
    ///
    /// # Errors
    ///
    /// Returns the error of writing the file.
    pub(crate) fn write(&self, path: &Path) -> io::Result<()> {
        fs::write(path, Feature::from(Geometry::from(&self.union)).to_string())
    }
}
