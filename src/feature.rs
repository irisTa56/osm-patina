//! A feature osmium builds from one OSM object of an extract.

use geo::BoundingRect;
use geojson::{JsonObject, JsonValue};

use crate::object::{Object, ObjectType};

/// A feature, with the object it was built from, and that object's version and
/// timestamp.
#[derive(Debug)]
pub(crate) struct Feature {
    object: Object,
    /// 0 where the object has none, as OSM's versions start at 1.
    version: i64,
    /// Seconds since 1970, and 0 where the object has none, as OSM's
    /// timestamps fall after 2004.
    timestamp: i64,
    geometry: geo_types::Geometry,
    /// The object's tags, among the attributes osmium writes with them, whose
    /// names start with `@`.
    properties: JsonObject,
}

/// Why a line osmium wrote is not a feature.
#[derive(Debug, thiserror::Error)]
pub(crate) enum FeatureError {
    #[error("a feature is not GeoJSON: {0}")]
    NotGeoJson(geojson::Error),
    #[error("a feature has no {0}")]
    Lacking(&'static str),
    #[error("a feature has the type {0}, which no OSM object has")]
    NoSuchType(String),
    #[error("a feature's geometry cannot be read: {0}")]
    Geometry(geojson::Error),
}

impl Feature {
    /// Reads a feature from a line of the `GeoJSON` Text Sequence `osmium export`
    /// writes with the attributes `type`, `id`, `version`, and `timestamp`,
    /// which it writes as `@type`, `@id`, `@version`, and `@timestamp`, the
    /// last in seconds since 1970, and as 0 where the object has none.
    ///
    /// # Errors
    ///
    /// Returns [`FeatureError::NotGeoJson`] where the line is not a `GeoJSON`
    /// feature, [`FeatureError::Lacking`] where it lacks one of the
    /// attributes or its geometry, [`FeatureError::NoSuchType`] where its type
    /// is none OSM has, and [`FeatureError::Geometry`] where its geometry is
    /// not one `geo-types` represents.
    pub(crate) fn from_geojson(line: &str) -> Result<Self, FeatureError> {
        let feature: geojson::Feature = line.parse().map_err(FeatureError::NotGeoJson)?;
        let integer = |key: &'static str| {
            feature
                .property(key)
                .and_then(JsonValue::as_i64)
                .ok_or(FeatureError::Lacking(key))
        };
        let osm_type = feature
            .property("@type")
            .and_then(JsonValue::as_str)
            .ok_or(FeatureError::Lacking("@type"))?;
        let osm_type = ObjectType::from_name(osm_type)
            .ok_or_else(|| FeatureError::NoSuchType(osm_type.to_owned()))?;
        let object = Object::new(osm_type, integer("@id")?);
        let version = integer("@version")?;
        let timestamp = integer("@timestamp")?;
        let geometry = feature
            .geometry
            .ok_or(FeatureError::Lacking("geometry"))?
            .try_into()
            .map_err(FeatureError::Geometry)?;
        Ok(Self {
            object,
            version,
            timestamp,
            geometry,
            properties: feature.properties.unwrap_or_default(),
        })
    }

    /// The object the feature was built from.
    pub(crate) fn object(&self) -> Object {
        self.object
    }

    pub(crate) fn version(&self) -> i64 {
        self.version
    }

    pub(crate) fn timestamp(&self) -> i64 {
        self.timestamp
    }

    /// The value of the object's tag with this key.
    pub(crate) fn tag(&self, key: &str) -> Option<&str> {
        self.properties.get(key)?.as_str()
    }

    pub(crate) fn geometry(&self) -> &geo_types::Geometry {
        &self.geometry
    }

    /// Where the middle of the feature's bounding box comes along a Hilbert
    /// curve over the whole of longitude and latitude, by which features in
    /// order lie near those before and after them. 0 where it has no position.
    pub(crate) fn along_hilbert_curve(&self) -> u64 {
        /// The step of a curve of order 32 that `share` of a side falls in.
        #[expect(
            clippy::as_conversions,
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a share from 0 to 1 gives a step within u32, and `as` keeps any other there"
        )]
        fn step(share: f64) -> u32 {
            (share * f64::from(u32::MAX)) as u32
        }
        self.geometry.bounding_rect().map_or(0, |bounds| {
            let middle = bounds.center();
            let x = step((middle.x + 180.0) / 360.0);
            let y = step((middle.y + 90.0) / 180.0);
            fast_hilbert::xy2h(x, y, 32)
        })
    }
}
