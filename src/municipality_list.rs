//! The file a developer keeps, listing the municipalities a map is built for.

use std::fs;
use std::path::{Path, PathBuf};

/// The municipalities a list file names, in the order it names them.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct MunicipalityList {
    municipalities: Vec<Municipality>,
}

/// A municipality as a list line names it.
#[derive(Debug, PartialEq, Eq)]
enum Municipality {
    /// Matched against the `name` of a boundary relation.
    Name(String),
    /// The id of a boundary relation, written `relation/<id>` as in the
    /// relation's URL on openstreetmap.org.
    Relation(u64),
}

impl Municipality {
    /// Reads a line that is neither blank nor a comment, its spaces trimmed.
    fn from_line(line: &str) -> Self {
        line.strip_prefix("relation/")
            .filter(|id| id.bytes().all(|byte| byte.is_ascii_digit()))
            .and_then(|id| id.parse().ok())
            .map_or_else(|| Self::Name(line.to_owned()), Self::Relation)
    }
}

/// Why a list file gives no municipalities to build.
#[derive(Debug, thiserror::Error)]
pub(crate) enum ListError {
    #[error("{} cannot be read: {source}", path.display())]
    Unreadable {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("{} lists no municipality", path.display())]
    Empty { path: PathBuf },
}

impl MunicipalityList {
    /// Reads the list file at `path`.
    ///
    /// # Errors
    ///
    /// Returns [`ListError::Unreadable`] where the file cannot be read, and
    /// [`ListError::Empty`] where it names no municipality.
    pub(crate) fn read(path: &Path) -> Result<Self, ListError> {
        let contents = fs::read_to_string(path).map_err(|source| ListError::Unreadable {
            path: path.to_path_buf(),
            source,
        })?;
        let municipalities: Vec<Municipality> = contents
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty() && !line.starts_with('#'))
            .map(Municipality::from_line)
            .collect();
        if municipalities.is_empty() {
            return Err(ListError::Empty {
                path: path.to_path_buf(),
            });
        }
        Ok(Self { municipalities })
    }
}

#[cfg(test)]
mod tests {
    use std::env;

    use super::*;

    /// Reads a list file holding `contents`, written for the test that names it.
    fn read(name: &str, contents: &str) -> MunicipalityList {
        let path = env::temp_dir().join(format!("osm-patina-{name}.txt"));
        fs::write(&path, contents).expect("the list is written");
        MunicipalityList::read(&path).expect("the list names a municipality")
    }

    #[test]
    fn a_line_of_relation_and_digits_is_a_boundary_relation_id() {
        assert_eq!(
            read("relation", "relation/123\n"),
            MunicipalityList {
                municipalities: vec![Municipality::Relation(123)],
            },
            "the line is not read as a relation id"
        );
    }

    /// `u64`'s parser takes a leading `+`, which no id on openstreetmap.org
    /// has.
    #[test]
    fn a_line_of_relation_and_more_than_digits_is_a_name() {
        assert_eq!(
            read("relation-sign", "relation/+123\nrelation/\n"),
            MunicipalityList {
                municipalities: vec![
                    Municipality::Name("relation/+123".to_owned()),
                    Municipality::Name("relation/".to_owned()),
                ],
            },
            "a line that is not relation/ and digits alone is read as an id"
        );
    }

    #[test]
    fn a_line_is_a_name_without_the_spaces_around_it() {
        assert_eq!(
            read("name", "  Example City \n"),
            MunicipalityList {
                municipalities: vec![Municipality::Name("Example City".to_owned())],
            },
            "the line is not read as the name"
        );
    }
}
