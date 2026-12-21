//! The administrative boundaries an extract holds.

use std::collections::HashMap;
use std::fmt;

use geojson::{FeatureCollection, GeoJson, Geometry, JsonValue};
use quick_xml::DeError;
use serde::Deserialize;

use crate::municipality_list::{Municipality, MunicipalityList};

/// The relations of an extract that are administrative boundaries.
#[derive(Debug, Deserialize)]
pub(crate) struct Boundaries {
    #[serde(rename = "relation", default)]
    boundaries: Vec<Boundary>,
}

/// An administrative boundary, as the relation that draws it.
#[derive(Debug, Deserialize)]
struct Boundary {
    #[serde(rename = "@id")]
    id: u64,
    #[serde(rename = "tag", default)]
    tags: Vec<Tag>,
    /// The area osmium assembled the boundary into, which it does only for
    /// a boundary whose ways are all there and close its rings.
    #[serde(skip)]
    area: Option<Geometry>,
}

#[derive(Debug, Deserialize)]
struct Tag {
    #[serde(rename = "@k")]
    key: String,
    #[serde(rename = "@v")]
    value: String,
}

impl Boundary {
    /// The value of the tag whose key is `key`.
    fn tag(&self, key: &str) -> Option<&str> {
        self.tags
            .iter()
            .find(|tag| tag.key == key)
            .map(|tag| tag.value.as_str())
    }

    /// Whether `municipality` is a way to list this boundary.
    fn is_listed_as(&self, municipality: &Municipality) -> bool {
        match municipality {
            Municipality::Name(name) => self.tag("name") == Some(name),
            Municipality::Relation(id) => self.id == *id,
        }
    }
}

impl fmt::Display for Boundary {
    /// Writes the boundary's id as a list line gives it, with the level that
    /// tells a ward from a city.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} ", Municipality::Relation(self.id))?;
        match self.tag("admin_level") {
            Some(level) => write!(f, "(admin_level {level})"),
            None => f.write_str("(no admin_level)"),
        }
    }
}

/// A listed name that several boundaries have.
#[derive(Debug)]
pub(crate) struct SharedName {
    name: String,
    boundaries: Vec<String>,
}

impl fmt::Display for SharedName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "several administrative boundaries are named {}; list the one meant by its id:",
            self.name
        )?;
        for boundary in &self.boundaries {
            write!(f, "\n  {boundary}")?;
        }
        Ok(())
    }
}

/// Why the municipalities of a list are not boundaries a map can be built
/// from.
#[derive(Debug)]
pub(crate) enum Refusal<'list> {
    /// Municipalities that are no boundary, in the order the list gives them,
    /// and the names it gives that several boundaries have.
    Unmatched {
        lacking: Vec<&'list Municipality>,
        shared_names: Vec<SharedName>,
    },
    /// Municipalities whose boundary osmium could not assemble into an area,
    /// in the order the list gives them.
    Incomplete(Vec<&'list Municipality>),
}

/// Why what osmium wrote cannot be read.
#[derive(Debug, thiserror::Error)]
pub(crate) enum ReadError {
    #[error("the boundaries are not OSM XML: {0}")]
    Relations(DeError),
    #[error("the areas are not GeoJSON: {0}")]
    Areas(geojson::Error),
}

impl Boundaries {
    /// Reads the boundaries from an OSM XML document whose relations are all
    /// administrative boundaries, and the areas osmium assembled from them
    /// from a `GeoJSON` feature collection whose features carry osmium's `@type`
    /// and `@id`.
    ///
    /// # Errors
    ///
    /// Returns [`ReadError::Relations`] where the first is not OSM XML, and
    /// [`ReadError::Areas`] where the second is not a `GeoJSON` feature
    /// collection.
    pub(crate) fn read(relations: &[u8], areas: &[u8]) -> Result<Self, ReadError> {
        let mut boundaries: Self =
            quick_xml::de::from_reader(relations).map_err(ReadError::Relations)?;
        let areas = GeoJson::from_reader(areas)
            .map_err(geojson::Error::from)
            .and_then(FeatureCollection::try_from)
            .map_err(ReadError::Areas)?;
        // An area osmium assembles from a closed way has the type `way`, and
        // its id may be a relation's.
        let mut areas: HashMap<u64, Geometry> = areas
            .features
            .into_iter()
            .filter(|area| area.property("@type").and_then(JsonValue::as_str) == Some("relation"))
            .filter_map(|area| {
                let id = area.property("@id").and_then(JsonValue::as_u64)?;
                Some((id, area.geometry?))
            })
            .collect();
        for boundary in &mut boundaries.boundaries {
            boundary.area = areas.remove(&boundary.id);
        }
        Ok(boundaries)
    }

    /// Checks that each municipality of `list` is one of these boundaries
    /// alone, and then that osmium assembled each of those boundaries, and
    /// returns the area of each, once however many lines name it, in the
    /// order the list first names them.
    ///
    /// # Errors
    ///
    /// Returns [`Refusal::Unmatched`] where a municipality is none of these
    /// boundaries or several, and otherwise [`Refusal::Incomplete`] where the
    /// boundary of one was not assembled.
    pub(crate) fn check<'list>(
        &self,
        list: &'list MunicipalityList,
    ) -> Result<Vec<&Geometry>, Refusal<'list>> {
        let mut lacking = Vec::new();
        let mut shared_names = Vec::new();
        let mut incomplete = Vec::new();
        let mut matched_ids = Vec::new();
        let mut areas = Vec::new();
        for municipality in list.municipalities() {
            let matched: Vec<&Boundary> = self
                .boundaries
                .iter()
                .filter(|boundary| boundary.is_listed_as(municipality))
                .collect();
            match matched.as_slice() {
                [] => lacking.push(municipality),
                [boundary] => match &boundary.area {
                    Some(_) if matched_ids.contains(&boundary.id) => {}
                    Some(area) => {
                        matched_ids.push(boundary.id);
                        areas.push(area);
                    }
                    None => incomplete.push(municipality),
                },
                _ => shared_names.push(SharedName {
                    name: municipality.to_string(),
                    boundaries: matched.iter().map(ToString::to_string).collect(),
                }),
            }
        }
        if !lacking.is_empty() || !shared_names.is_empty() {
            return Err(Refusal::Unmatched {
                lacking,
                shared_names,
            });
        }
        if !incomplete.is_empty() {
            return Err(Refusal::Incomplete(incomplete));
        }
        Ok(areas)
    }
}
