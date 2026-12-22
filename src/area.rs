//! The area a map is built for, which the extract is cut to.

use std::fmt;
use std::fs;
use std::io;
use std::path::Path;

use geo::indexed::IntervalTreeMultiPolygon;
use geo::{CoordsIter, Intersects, unary_union};
use geo_types::MultiPolygon;
use geojson::Geometry;

use crate::feature::Feature;

/// The area of the municipalities a map is built for.
pub(crate) struct Area {
    /// The municipalities' boundaries merged into one, since `osmium extract`
    /// loses objects where the polygons it is given overlap.
    union: MultiPolygon,
    /// The boundaries before they were merged, each indexed to be asked of
    /// many points. Merging moves a corner by a fraction of the precision OSM
    /// has, which can put a node on that corner outside.
    boundaries: Vec<IntervalTreeMultiPolygon<f64>>,
}

impl fmt::Debug for Area {
    /// Leaves out the indexes, which are not [`fmt::Debug`].
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Area")
            .field("union", &self.union)
            .finish_non_exhaustive()
    }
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
            boundaries: boundaries
                .iter()
                .map(IntervalTreeMultiPolygon::new)
                .collect(),
        })
    }

    /// Whether `feature` has a node inside the area or on its edge.
    pub(crate) fn reaches(&self, feature: &Feature) -> bool {
        feature.geometry().coords_iter().any(|node| {
            self.boundaries
                .iter()
                .any(|boundary| boundary.intersects(&node))
        })
    }

    /// Writes the area to `path` as a `GeoJSON` feature, which `osmium extract`
    /// takes as the polygon to cut to.
    ///
    /// # Errors
    ///
    /// Returns the error of writing the file.
    pub(crate) fn write(&self, path: &Path) -> io::Result<()> {
        let area = geojson::Feature::from(Geometry::from(&self.union));
        fs::write(path, area.to_string())
    }
}
