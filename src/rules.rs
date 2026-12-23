//! The rules that say which features the map holds.

use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

use geojson::{JsonObject, JsonValue};
use serde::Deserialize;

use crate::feature::Feature;

/// The rules a map is built by, which a file gives as TOML.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Rules {
    include: Include,
    #[serde(default)]
    exclude: Exclude,
}

/// What brings a feature onto the map, in two lists by the shape a closed way
/// with it has by default.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Include {
    area_by_default: Vec<Match>,
    line_by_default: Vec<Match>,
}

impl Include {
    /// Refuses lists, read from the file at `path`, that would build an empty
    /// map or that contradict each other.
    fn check(&self, path: &Path) -> Result<(), RulesError> {
        if self.area_by_default.is_empty() && self.line_by_default.is_empty() {
            return Err(RulesError::NothingIncluded {
                path: path.to_owned(),
            });
        }
        let in_both: Vec<String> = self
            .area_by_default
            .iter()
            .filter(|entry| self.line_by_default.contains(entry))
            .map(ToString::to_string)
            .collect();
        if in_both.is_empty() {
            Ok(())
        } else {
            Err(RulesError::InBothLists {
                path: path.to_owned(),
                matches: in_both,
            })
        }
    }

    /// What makes an area of a closed way, as osmium's filter expressions: a
    /// key is written with the values of it that the other list takes out, as
    /// in `natural!=cliff,coastline`.
    fn area_expressions(&self) -> Vec<String> {
        self.area_by_default
            .iter()
            .map(|area| {
                let lines: Vec<&str> = self
                    .line_by_default
                    .iter()
                    .filter(|line| area.value.is_none() && line.key == area.key)
                    .filter_map(|line| line.value.as_deref())
                    .collect();
                if lines.is_empty() {
                    area.to_string()
                } else {
                    format!("{}!={}", area.key, lines.join(","))
                }
            })
            .collect()
    }
}

/// What keeps a feature off the map though it is included.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Exclude {
    any_of: Vec<Match>,
    /// Tags that bring a feature back from the exclusion of their key.
    #[serde(default)]
    except: Vec<Match>,
}

impl Exclude {
    /// Refuses exceptions, read from the file at `path`, that are none to a key
    /// the features are left out by.
    fn check(&self, path: &Path) -> Result<(), RulesError> {
        let idle: Vec<String> = self
            .except
            .iter()
            .filter(|tag| {
                let of_a_key = self
                    .any_of
                    .iter()
                    .any(|entry| entry.value.is_none() && entry.key == tag.key);
                !of_a_key || self.any_of.contains(tag)
            })
            .map(ToString::to_string)
            .collect();
        if idle.is_empty() {
            Ok(())
        } else {
            Err(RulesError::NoException {
                path: path.to_owned(),
                matches: idle,
            })
        }
    }

    /// Whether `feature` has any of the keys or tags, but for a tag excepted
    /// from its key.
    fn matches(&self, feature: &Feature) -> bool {
        self.any_of.iter().any(|entry| {
            entry.matches(feature)
                && !self
                    .except
                    .iter()
                    .any(|tag| tag.key == entry.key && tag.matches(feature))
        })
    }
}

/// A key, or one tag of it, that a feature may have.
#[derive(Debug, Deserialize, PartialEq)]
#[serde(try_from = "String")]
struct Match {
    key: String,
    /// `None` where any value of the key matches.
    value: Option<String>,
}

/// Why a rule names no one key or tag.
#[derive(Debug, thiserror::Error)]
#[error("`{0}` is not one key or one tag, such as `building` or `natural=cliff`")]
struct MatchError(String);

impl TryFrom<String> for Match {
    type Error = MatchError;

    /// Reads a match as the rules write it, `key` or `key=value`.
    ///
    /// # Errors
    ///
    /// Returns [`MatchError`] where the key or the value is empty, has a space
    /// around it, or holds a character by which osmium would read more than one
    /// key or tag there:
    /// <https://docs.osmcode.org/osmium/latest/osmium-export.html#filter-expressions>
    fn try_from(text: String) -> Result<Self, Self::Error> {
        let (key, value) = match text.split_once('=') {
            Some((key, value)) => (key, Some(value)),
            None => (text.as_str(), None),
        };
        let is_one = |part: &str, operators: [char; 3]| {
            !part.is_empty() && part.trim() == part && !part.contains(operators)
        };
        if !is_one(key, [',', '*', '!'])
            || !value.is_none_or(|value| is_one(value, [',', '*', '=']))
        {
            return Err(MatchError(text));
        }
        Ok(Self {
            key: key.to_owned(),
            value: value.map(str::to_owned),
        })
    }
}

impl fmt::Display for Match {
    /// Writes the match as the rules do.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.value {
            Some(value) => write!(f, "{}={value}", self.key),
            None => f.write_str(&self.key),
        }
    }
}

impl Match {
    /// Whether `feature` has the key, with the value where the match names one.
    fn matches(&self, feature: &Feature) -> bool {
        feature
            .tag(&self.key)
            .is_some_and(|tagged| self.value.as_deref().is_none_or(|value| value == tagged))
    }
}

/// Why a file gives no rules to build by.
#[derive(Debug, thiserror::Error)]
pub(crate) enum RulesError {
    #[error("{} cannot be read: {source}", path.display())]
    Unreadable {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("{} does not hold rules: {source}", path.display())]
    NotRules {
        path: PathBuf,
        source: toml::de::Error,
    },
    #[error("{} includes no key or tag", path.display())]
    NothingIncluded { path: PathBuf },
    #[error("{} has in both lists: {}", path.display(), .matches.join(", "))]
    InBothLists { path: PathBuf, matches: Vec<String> },
    #[error(
        "{} has in `except` what is not a tag of a key in `any_of`, or is in `any_of` itself: {}",
        path.display(),
        .matches.join(", ")
    )]
    NoException { path: PathBuf, matches: Vec<String> },
}

impl Rules {
    /// Reads the rules from the file at `path`.
    ///
    /// # Errors
    ///
    /// Returns [`RulesError::Unreadable`] where the file cannot be read,
    /// [`RulesError::NotRules`] where it does not hold rules as TOML,
    /// [`RulesError::NothingIncluded`] where both lists of `[include]` are
    /// empty, [`RulesError::InBothLists`] where they share a key or a tag, and
    /// [`RulesError::NoException`] where an entry of `except` is no exception to
    /// a key in `any_of`.
    pub(crate) fn read(path: &Path) -> Result<Self, RulesError> {
        let text = fs::read_to_string(path).map_err(|source| RulesError::Unreadable {
            path: path.to_owned(),
            source,
        })?;
        let rules: Self = toml::from_str(&text).map_err(|source| RulesError::NotRules {
            path: path.to_owned(),
            source,
        })?;
        rules.include.check(path)?;
        rules.exclude.check(path)?;
        Ok(rules)
    }

    /// The configuration by which `osmium export` writes each closed way once,
    /// as the line or the area the rules take it for:
    /// <https://docs.osmcode.org/osmium/latest/osmium-export.html#area-handling>
    pub(crate) fn export_config(&self) -> JsonObject {
        let areas = self.include.area_expressions();
        // osmium takes an empty list for one that every tag is in.
        let areas = if areas.is_empty() {
            JsonValue::from(false)
        } else {
            JsonValue::from(areas)
        };
        // With no `linear_tags`, a closed way that matches none of these is a
        // line. `area=yes` and `area=no` go before them.
        JsonObject::from_iter([("area_tags".to_owned(), areas)])
    }

    /// Whether the rules bring `feature` onto the map, if they do not also
    /// [exclude](Self::exclude) it.
    pub(crate) fn include(&self, feature: &Feature) -> bool {
        self.include
            .area_by_default
            .iter()
            .chain(&self.include.line_by_default)
            .any(|entry| entry.matches(feature))
    }

    /// Whether the rules keep `feature` off the map though they include it.
    pub(crate) fn exclude(&self, feature: &Feature) -> bool {
        self.exclude.matches(feature)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A key takes out every value of its own that is a line, and no value of
    /// another key. A tag stands as it is.
    #[test]
    fn areas_are_written_for_osmium_with_the_lines_of_their_key_taken_out() {
        let rules: Rules = toml::from_str(
            r#"
            [include]
            area_by_default = ["building", "natural", "leisure", "highway=rest_area"]
            line_by_default = [
                "highway", "highway=steps", "natural=cliff", "leisure=track", "natural=coastline",
            ]
            "#,
        )
        .expect("the text holds rules");
        assert_eq!(
            JsonValue::from(rules.export_config()).to_string(),
            r#"{"area_tags":["building","natural!=cliff,coastline","leisure!=track","highway=rest_area"]}"#
        );
    }
}
