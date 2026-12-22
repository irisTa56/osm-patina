//! A feature osmium builds from one OSM object of an extract.

use geojson::{JsonObject, JsonValue};

/// A feature, with the type, id, version, and timestamp of the object it was
/// built from.
#[derive(Debug)]
pub(crate) struct Feature {
    osm_type: String,
    osm_id: i64,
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
    /// attributes or its geometry, and [`FeatureError::Geometry`] where its
    /// geometry is not one `geo-types` represents.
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
            .ok_or(FeatureError::Lacking("@type"))?
            .to_owned();
        let osm_id = integer("@id")?;
        let version = integer("@version")?;
        let timestamp = integer("@timestamp")?;
        let geometry = feature
            .geometry
            .ok_or(FeatureError::Lacking("geometry"))?
            .try_into()
            .map_err(FeatureError::Geometry)?;
        Ok(Self {
            osm_type,
            osm_id,
            version,
            timestamp,
            geometry,
            properties: feature.properties.unwrap_or_default(),
        })
    }

    pub(crate) fn osm_type(&self) -> &str {
        &self.osm_type
    }

    pub(crate) fn osm_id(&self) -> i64 {
        self.osm_id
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
}
