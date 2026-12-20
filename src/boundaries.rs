//! The administrative boundaries an extract holds.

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
}
