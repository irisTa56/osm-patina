//! The administrative boundaries an extract holds.

use quick_xml::DeError;
use serde::Deserialize;

use crate::municipality_list::MunicipalityList;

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

    /// The relation ids `list` gives that are none of these boundaries', in the
    /// order it gives them.
    pub(crate) fn ids_lacking(&self, list: &MunicipalityList) -> Vec<u64> {
        list.relation_ids()
            .filter(|id| !self.boundaries.iter().any(|boundary| boundary.id == *id))
            .collect()
    }
}
