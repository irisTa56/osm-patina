//! The file a developer keeps, listing the municipalities a map is built for.

use std::fs;
use std::path::{Path, PathBuf};

/// The municipalities a list file names, in the order it names them.
#[derive(Debug)]
pub(crate) struct MunicipalityList {
    #[expect(
        dead_code,
        reason = "read once the build looks up each municipality's boundary"
    )]
    municipalities: Vec<String>,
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
        let municipalities: Vec<String> = contents
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty() && !line.starts_with('#'))
            .map(str::to_owned)
            .collect();
        if municipalities.is_empty() {
            return Err(ListError::Empty {
                path: path.to_path_buf(),
            });
        }
        Ok(Self { municipalities })
    }
}
