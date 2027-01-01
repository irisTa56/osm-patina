//! Features written as `GeoParquet`, the format tylertoo builds tiles from.

use std::env;
use std::path::Path;
use std::sync::{Arc, LazyLock};

use arrow_array::{ArrayRef, BinaryArray, Int64Array, RecordBatch, StringArray};
use arrow_schema::{DataType, Field, Schema};
use parquet::arrow::ArrowWriter;
use parquet::basic::{Compression, ZstdLevel};
use parquet::errors::ParquetError;
use parquet::file::metadata::KeyValue;
use parquet::file::properties::WriterProperties;
use tempfile::TempPath;

use crate::feature::Feature;
use crate::object::Object;

/// The `GeoParquet` 1.1 metadata of the one geometry column, as WKB in
/// longitude and latitude, which a missing `crs` stands for:
/// <https://geoparquet.org/releases/v1.1.0/>
///
/// 1.1 rather than 2.0, whose native geometry type tylertoo reads as well,
/// since it is what tylertoo itself writes.
const GEO: &str = r#"{"version":"1.1.0","primary_column":"geometry","columns":{"geometry":{"encoding":"WKB","geometry_types":[]}}}"#;

/// How many features are written as one batch, which bounds the memory their
/// columns take beside the features themselves.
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
    /// In their own order, not the file's.
    objects: Vec<Object>,
}

impl GeoParquet {
    pub(crate) fn path(&self) -> &Path {
        &self.file
    }

    /// How many features the file holds.
    pub(crate) fn features(&self) -> usize {
        self.objects.len()
    }

    /// The objects the features were built from, in order.
    pub(crate) fn objects(&self) -> &[Object] {
        &self.objects
    }
}

/// The features to write as `GeoParquet`, held until all are there, since
/// tylertoo builds from features sorted by place and osmium writes them by type
/// and id.
#[derive(Debug, Default)]
pub(crate) struct GeoParquetWriter {
    rows: Vec<Row>,
}

/// A feature as its row of the file.
#[derive(Debug)]
struct Row {
    /// What the rows are sorted by.
    along_hilbert_curve: u64,
    object: Object,
    version: i64,
    timestamp: i64,
    /// As WKB.
    geometry: Vec<u8>,
}

/// Why features cannot be written.
#[derive(Debug, thiserror::Error)]
pub(crate) enum WriteError {
    #[error("no file for the features can be made in {directory}: {0}", directory = env::temp_dir().display())]
    NoFile(std::io::Error),
    #[error("the features cannot be written as Parquet in {directory}: {0}", directory = env::temp_dir().display())]
    Parquet(#[from] ParquetError),
    #[error("a feature's geometry cannot be written as WKB: {0}")]
    Wkb(wkb::error::WkbError),
}

impl GeoParquetWriter {
    /// Adds `feature` to those to write.
    ///
    /// # Errors
    ///
    /// Returns [`WriteError::Wkb`] where its geometry cannot be written as
    /// WKB.
    pub(crate) fn add(&mut self, feature: &Feature) -> Result<(), WriteError> {
        let mut geometry = Vec::new();
        wkb::writer::write_geometry(
            &mut geometry,
            feature.geometry(),
            &wkb::writer::WriteOptions {
                endianness: wkb::Endianness::LittleEndian,
            },
        )
        .map_err(WriteError::Wkb)?;
        self.rows.push(Row {
            along_hilbert_curve: feature.along_hilbert_curve(),
            object: feature.object(),
            version: feature.version(),
            timestamp: feature.timestamp(),
            geometry,
        });
        Ok(())
    }

    /// Writes the features, sorted by place, to a file in the system's
    /// directory for temporary files.
    ///
    /// # Errors
    ///
    /// Returns [`WriteError::NoFile`] where no file can be created there, and
    /// [`WriteError::Parquet`] where the features cannot be written to it.
    pub(crate) fn finish(mut self) -> Result<GeoParquet, WriteError> {
        // Stable, so that one extract always gives one order.
        self.rows.sort_by_key(|row| row.along_hilbert_curve);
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
        for rows in self.rows.chunks(BATCH) {
            writer.write(&batch(rows)?)?;
        }
        writer.close()?;
        let mut objects: Vec<Object> = self.rows.iter().map(|row| row.object).collect();
        objects.sort_unstable();
        Ok(GeoParquet {
            file: path,
            objects,
        })
    }
}

/// The rows as columns of the file.
fn batch(rows: &[Row]) -> Result<RecordBatch, ParquetError> {
    let columns: Vec<ArrayRef> = vec![
        Arc::new(StringArray::from_iter_values(
            rows.iter().map(|row| row.object.osm_type().name()),
        )),
        Arc::new(Int64Array::from_iter_values(
            rows.iter().map(|row| row.object.id()),
        )),
        Arc::new(Int64Array::from_iter_values(
            rows.iter().map(|row| row.version),
        )),
        Arc::new(Int64Array::from_iter_values(
            rows.iter().map(|row| row.timestamp),
        )),
        Arc::new(BinaryArray::from_iter_values(
            rows.iter().map(|row| &row.geometry),
        )),
    ];
    Ok(RecordBatch::try_new(Arc::clone(&SCHEMA), columns)?)
}

#[cfg(test)]
mod tests {
    use std::fs::File;

    use super::*;
    use parquet::file::reader::{FileReader, SerializedFileReader};

    /// More features than one batch holds are all written, and counted.
    #[test]
    fn features_past_one_batch_are_all_written_and_counted() {
        let mut writer = GeoParquetWriter::default();
        let total = BATCH * 2 + 1;
        for id in 0..total {
            let feature = Feature::from_geojson(&format!(
                r#"{{"type":"Feature","geometry":{{"type":"Point","coordinates":[0.0,0.0]}},"properties":{{"@type":"node","@id":{id},"@version":1,"@timestamp":0}}}}"#
            ))
            .expect("the line is a feature");
            writer.add(&feature).expect("the feature is added");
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
