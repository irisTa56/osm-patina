//! Features written as `GeoParquet`, the format tylertoo builds tiles from.

use std::fs::File;
use std::path::Path;
use std::sync::{Arc, LazyLock};

use arrow_array::builder::{BinaryBuilder, Int64Builder, StringBuilder};
use arrow_array::{ArrayRef, RecordBatch};
use arrow_schema::{DataType, Field, Schema};
use parquet::arrow::ArrowWriter;
use parquet::basic::{Compression, ZstdLevel};
use parquet::errors::ParquetError;
use parquet::file::metadata::KeyValue;
use parquet::file::properties::WriterProperties;
use tempfile::TempPath;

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

/// A `GeoParquet` file of features, which is removed once dropped.
#[derive(Debug)]
pub(crate) struct GeoParquet {
    file: TempPath,
    features: usize,
}

impl GeoParquet {
    pub(crate) fn path(&self) -> &Path {
        &self.file
    }

    /// How many features the file holds.
    pub(crate) fn features(&self) -> usize {
        self.features
    }
}

/// A `GeoParquet` file being written, one feature at a time.
pub(crate) struct GeoParquetWriter {
    file: TempPath,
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
            .field("file", &self.file)
            .field("written", &self.written)
            .finish_non_exhaustive()
    }
}

/// Why features cannot be written.
#[derive(Debug, thiserror::Error)]
pub(crate) enum WriteError {
    #[error("a file for the features cannot be made: {0}")]
    NoFile(std::io::Error),
    #[error("the features cannot be written as Parquet: {0}")]
    Parquet(#[from] ParquetError),
    #[error("a feature's geometry cannot be written as WKB: {0}")]
    Wkb(wkb::error::WkbError),
}

impl GeoParquetWriter {
    /// Starts a file in the system's directory for temporary files.
    ///
    /// # Errors
    ///
    /// Returns [`WriteError::NoFile`] where no file can be created there, and
    /// [`WriteError::Parquet`] where its header cannot be written.
    pub(crate) fn create() -> Result<Self, WriteError> {
        let (file, path) = tempfile::Builder::new()
            .prefix("osm-patina-")
            .suffix(".parquet")
            .tempfile()
            .map_err(WriteError::NoFile)?
            .into_parts();
        let properties = WriterProperties::builder()
            .set_compression(Compression::ZSTD(ZstdLevel::default()))
            .build();
        let mut writer = ArrowWriter::try_new(file, Arc::clone(&SCHEMA), Some(properties))?;
        // The Arrow schema's own metadata reaches only the footer's
        // `ARROW:schema`, which readers that are not Arrow's do not look in.
        writer.append_key_value_metadata(KeyValue::new("geo".to_owned(), GEO.to_owned()));
        Ok(Self {
            file: path,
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

    /// Writes what is held and the file's footer.
    ///
    /// # Errors
    ///
    /// Returns [`WriteError::Parquet`] where either cannot be written.
    pub(crate) fn finish(mut self) -> Result<GeoParquet, WriteError> {
        self.flush()?;
        self.writer.close()?;
        Ok(GeoParquet {
            file: self.file,
            features: self.written,
        })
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
        let batch =
            RecordBatch::try_new(Arc::clone(&SCHEMA), columns).map_err(ParquetError::from)?;
        self.writer.write(&batch)?;
        self.written += self.held;
        self.held = 0;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use parquet::file::reader::{FileReader, SerializedFileReader};

    /// More features than one batch holds are all written, and counted.
    #[test]
    fn features_past_one_batch_are_all_written_and_counted() {
        let mut writer = GeoParquetWriter::create().expect("the file is created");
        let total = BATCH * 2 + 1;
        for id in 0..total {
            let feature = Feature::from_geojson(&format!(
                r#"{{"type":"Feature","geometry":{{"type":"Point","coordinates":[0.0,0.0]}},"properties":{{"@type":"node","@id":{id},"@version":1,"@timestamp":0}}}}"#
            ))
            .expect("the line is a feature");
            writer.write(&feature).expect("the feature is written");
        }
        let written = writer.finish().expect("the file is finished");
        assert_eq!(written.features(), total, "the count");
        let file = File::open(written.path()).expect("the file is at its path");
        let rows = SerializedFileReader::new(file)
            .expect("the file is Parquet")
            .metadata()
            .file_metadata()
            .num_rows();
        assert_eq!(
            usize::try_from(rows).ok(),
            Some(total),
            "the rows in the file"
        );
    }
}
