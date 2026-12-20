//! The administrative boundaries an extract holds.

use std::fmt;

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

impl Boundaries {
    /// Reads an OSM XML document whose relations are all administrative
    /// boundaries.
    ///
    /// # Errors
    ///
    /// Returns an error where the document is not OSM XML.
    pub(crate) fn from_xml(xml: &[u8]) -> Result<Self, DeError> {
        quick_xml::de::from_reader(xml)
    }

    /// The municipalities of `list` that are none of these boundaries, in the
    /// order it gives them.
    pub(crate) fn lacking<'list>(&self, list: &'list MunicipalityList) -> Vec<&'list Municipality> {
        list.municipalities()
            .iter()
            .filter(|municipality| {
                !self
                    .boundaries
                    .iter()
                    .any(|boundary| boundary.is_listed_as(municipality))
            })
            .collect()
    }

    /// The names `list` gives that several of these boundaries have, in the
    /// order it gives them.
    pub(crate) fn shared_names(&self, list: &MunicipalityList) -> Vec<SharedName> {
        list.municipalities()
            .iter()
            .filter_map(|municipality| {
                let boundaries: Vec<String> = self
                    .boundaries
                    .iter()
                    .filter(|boundary| boundary.is_listed_as(municipality))
                    .map(ToString::to_string)
                    .collect();
                (boundaries.len() > 1).then(|| SharedName {
                    name: municipality.to_string(),
                    boundaries,
                })
            })
            .collect()
    }
}
