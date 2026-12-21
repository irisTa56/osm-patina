//! Features written as `GeoParquet`, the format tylertoo builds tiles from.

use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};

use arrow_array::builder::{BinaryBuilder, Int64Builder, StringBuilder};
use arrow_array::{ArrayRef, RecordBatch};
use arrow_schema::{DataType, Field, Schema};
use parquet::arrow::ArrowWriter;
use parquet::basic::{Compression, ZstdLevel};
use parquet::errors::ParquetError;
use parquet::file::metadata::KeyValue;
use parquet::file::properties::WriterProperties;

use crate::feature::Feature;

/// The `GeoParquet` 1.1 metadata of the one geometry column, as WKB in
/// longitude and latitude, which a missing `crs` stands for:
/// <https://geoparquet.org/releases/v1.1.0/>
///
/// 1.1 rather than 2.0, whose native geometry type tylertoo reads as well,
/// since it is what tylertoo itself writes.
const GEO: &str = r#"{"version":"1.1.0","primary_column":"geometry","columns":{"geometry":{"encoding":"WKB","geometry_types":[]}}}"#;

/// How many features are held before they are written as one batch, which
/// bounds the memory a large area takes.
const BATCH: usize = 65_536;

static SCHEMA: LazyLock<Arc<Schema>> = LazyLock::new(|| {
    Arc::new(Schema::new(vec![
        Field::new("osm_type", DataType::Utf8, false),
        Field::new("osm_id", DataType::Int64, false),
        Field::new("version", DataType::Int64, false),
        Field::new("timestamp", DataType::Int64, false),
        Field::new("geometry", DataType::Binary, false),
    ]))
});

/// A `GeoParquet` file being written, one feature at a time.
pub(crate) struct GeoParquetWriter {
    path: PathBuf,
    writer: ArrowWriter<File>,
    osm_types: StringBuilder,
    osm_ids: Int64Builder,
    versions: Int64Builder,
    timestamps: Int64Builder,
    geometries: BinaryBuilder,
    held: usize,
    written: usize,
}

impl std::fmt::Debug for GeoParquetWriter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GeoParquetWriter")
            .field("path", &self.path)
            .field("written", &self.written)
            .finish_non_exhaustive()
    }
}

/// Why features cannot be written.
#[derive(Debug, thiserror::Error)]
pub(crate) enum WriteError {
    #[error("{} cannot be written: {source}", path.display())]
    Unwritable {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("{} cannot be written as Parquet: {source}", path.display())]
    Parquet { path: PathBuf, source: ParquetError },
    #[error("a feature's geometry cannot be written as WKB: {0}")]
    Wkb(wkb::error::WkbError),
}

impl GeoParquetWriter {
    /// Creates the file at `path`, replacing any there.
    ///
    /// # Errors
    ///
    /// Returns [`WriteError::Unwritable`] where the file cannot be created,
    /// and [`WriteError::Parquet`] where its header cannot be written.
    pub(crate) fn create(path: &Path) -> Result<Self, WriteError> {
        let file = File::create(path).map_err(|source| WriteError::Unwritable {
            path: path.to_path_buf(),
            source,
        })?;
        let properties = WriterProperties::builder()
            .set_compression(Compression::ZSTD(ZstdLevel::default()))
            .build();
        let mut writer = ArrowWriter::try_new(file, Arc::clone(&SCHEMA), Some(properties))
            .map_err(|source| WriteError::Parquet {
                path: path.to_path_buf(),
                source,
            })?;
        // The Arrow schema's own metadata reaches only the footer's
        // `ARROW:schema`, which readers that are not Arrow's do not look in.
        writer.append_key_value_metadata(KeyValue::new("geo".to_owned(), GEO.to_owned()));
        Ok(Self {
            path: path.to_path_buf(),
            writer,
            osm_types: StringBuilder::new(),
            osm_ids: Int64Builder::new(),
            versions: Int64Builder::new(),
            timestamps: Int64Builder::new(),
            geometries: BinaryBuilder::new(),
            held: 0,
            written: 0,
        })
    }

    /// Adds `feature` to the file.
    ///
    /// # Errors
    ///
    /// Returns [`WriteError::Wkb`] where its geometry cannot be written as
    /// WKB, and [`WriteError::Parquet`] where a batch cannot be written.
    pub(crate) fn write(&mut self, feature: &Feature) -> Result<(), WriteError> {
        let mut geometry = Vec::new();
        wkb::writer::write_geometry(
            &mut geometry,
            feature.geometry(),
            &wkb::writer::WriteOptions {
                endianness: wkb::Endianness::LittleEndian,
            },
        )
        .map_err(WriteError::Wkb)?;
        self.osm_types.append_value(feature.osm_type());
        self.osm_ids.append_value(feature.osm_id());
        self.versions.append_value(feature.version());
        self.timestamps.append_value(feature.timestamp());
        self.geometries.append_value(geometry);
        self.held += 1;
        if self.held == BATCH {
            self.flush()?;
        }
        Ok(())
    }

    /// Writes what is held and the file's footer, and returns how many
    /// features the file holds.
    ///
    /// # Errors
    ///
    /// Returns [`WriteError::Parquet`] where either cannot be written.
    pub(crate) fn finish(mut self) -> Result<usize, WriteError> {
        self.flush()?;
        let path = self.path;
        self.writer
            .close()
            .map_err(|source| WriteError::Parquet { path, source })?;
        Ok(self.written)
    }

    /// Writes the features held as one batch.
    fn flush(&mut self) -> Result<(), WriteError> {
        let columns: Vec<ArrayRef> = vec![
            Arc::new(self.osm_types.finish()),
            Arc::new(self.osm_ids.finish()),
            Arc::new(self.versions.finish()),
            Arc::new(self.timestamps.finish()),
            Arc::new(self.geometries.finish()),
        ];
        let batch = RecordBatch::try_new(Arc::clone(&SCHEMA), columns)
            .map_err(|source| self.parquet_error(ParquetError::from(source)))?;
        self.writer
            .write(&batch)
            .map_err(|source| self.parquet_error(source))?;
        self.written += self.held;
        self.held = 0;
        Ok(())
    }

    fn parquet_error(&self, source: ParquetError) -> WriteError {
        WriteError::Parquet {
            path: self.path.clone(),
            source,
        }
    }
}
