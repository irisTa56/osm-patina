//! An object of OpenStreetMap, which a feature is built from.

use std::fmt::{self, Display, Formatter};

/// An object by its type and id, which no two objects share. Ordered by
/// type, nodes first and relations last, and then by id.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Object {
    osm_type: ObjectType,
    id: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum ObjectType {
    Node,
    Way,
    Relation,
}

impl Object {
    pub(crate) fn new(osm_type: ObjectType, id: i64) -> Self {
        Self { osm_type, id }
    }

    pub(crate) fn osm_type(self) -> ObjectType {
        self.osm_type
    }

    pub(crate) fn id(self) -> i64 {
        self.id
    }
}

/// As in the object's URL on openstreetmap.org, such as `way/120`.
impl Display for Object {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.osm_type.name(), self.id)
    }
}

impl ObjectType {
    /// The type of this name, or `None` where OSM has none of it.
    pub(crate) fn from_name(name: &str) -> Option<Self> {
        [Self::Node, Self::Way, Self::Relation]
            .into_iter()
            .find(|osm_type| osm_type.name() == name)
    }

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Node => "node",
            Self::Way => "way",
            Self::Relation => "relation",
        }
    }
}
