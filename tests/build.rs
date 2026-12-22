//! Runs the command that builds the archive, as a developer would.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::LazyLock;

use arrow_array::{Array, BinaryArray, Int64Array, RecordBatch, StringArray};
use geojson::JsonValue;
use parquet::arrow::arrow_reader::ParquetRecordBatchReaderBuilder;

/// `tests/fixtures/municipalities.opl` as the PBF file an extract is.
static EXTRACT: LazyLock<PathBuf> = LazyLock::new(|| {
    let path = scratch("municipalities.osm.pbf");
    let status = Command::new("osmium")
        .args(["cat", "--no-progress", "--overwrite", "--output"])
        .arg(&path)
        .arg("tests/fixtures/municipalities.opl")
        .status()
        .expect("osmium, which `mise install` installs, starts");
    assert!(status.success(), "osmium cannot convert the fixture");
    path
});

/// The path of a file of this name that a test may write.
fn scratch(name: &str) -> PathBuf {
    Path::new(env!("CARGO_TARGET_TMPDIR")).join(name)
}

/// `osm-patina build` on the extract at `extract` and the list at `list`,
/// writing beside the list.
fn command(extract: &Path, list: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_osm-patina"));
    command
        .arg("build")
        .arg("--extract")
        .arg(extract)
        .arg("--municipalities")
        .arg(list)
        .arg("--output")
        .arg(output(list));
    command
}

/// Where the command run on the list at `list` writes.
fn output(list: &Path) -> PathBuf {
    list.with_extension("parquet")
}

/// A feature as the command writes it: its object's type, id, version, and
/// timestamp in seconds since 1970, and its geometry as WKB.
#[derive(Debug, PartialEq)]
struct Written {
    osm_type: String,
    osm_id: i64,
    version: i64,
    timestamp: i64,
    geometry: Vec<u8>,
}

impl Written {
    /// The type, id, version, and timestamp of the feature.
    fn object(&self) -> (&str, i64, i64, i64) {
        (&self.osm_type, self.osm_id, self.version, self.timestamp)
    }
}

/// The features the command run on the list at `list` wrote.
fn written(list: &Path) -> Vec<Written> {
    let file = fs::File::open(output(list)).expect("the command wrote its output");
    let batches = ParquetRecordBatchReaderBuilder::try_new(file)
        .expect("the output is Parquet")
        .build()
        .expect("the output can be read");
    let mut written = Vec::new();
    for batch in batches {
        let batch = batch.expect("a batch of the output can be read");
        let osm_types = column::<StringArray>(&batch, "osm_type");
        let osm_ids = column::<Int64Array>(&batch, "osm_id");
        let versions = column::<Int64Array>(&batch, "version");
        let timestamps = column::<Int64Array>(&batch, "timestamp");
        let geometries = column::<BinaryArray>(&batch, "geometry");
        for row in 0..batch.num_rows() {
            written.push(Written {
                osm_type: osm_types.value(row).to_owned(),
                osm_id: osm_ids.value(row),
                version: versions.value(row),
                timestamp: timestamps.value(row),
                geometry: geometries.value(row).to_vec(),
            });
        }
    }
    written
}

/// The column of `batch` named `name`, as an array of type `A`.
fn column<'batch, A: 'static>(batch: &'batch RecordBatch, name: &str) -> &'batch A {
    batch
        .column_by_name(name)
        .unwrap_or_else(|| panic!("the output has no column {name}"))
        .as_any()
        .downcast_ref()
        .unwrap_or_else(|| panic!("the output's column {name} is not of the type expected"))
}

/// Runs `osm-patina build` on the fixture's extract and the list at `list`.
fn build(list: &Path) -> Output {
    command(&EXTRACT, list)
        .output()
        .expect("the command starts")
}

/// The features the command writes for a list of these contents.
fn built(name: &str, contents: &str) -> Vec<Written> {
    let path = list(name, contents);
    let output = build(&path);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    written(&path)
}

/// How many of `written` were built from the object of this type and id.
fn times(written: &[Written], osm_type: &str, osm_id: i64) -> usize {
    written
        .iter()
        .filter(|feature| feature.osm_type == osm_type && feature.osm_id == osm_id)
        .count()
}

/// Writes a municipality list for the test that names it, and returns its path.
fn list(name: &str, contents: &str) -> PathBuf {
    let path = scratch(name);
    fs::write(&path, contents).expect("the list is written");
    path
}

fn assert_refused(output: &Output) -> String {
    assert!(!output.status.success(), "it exited as if it had built");
    String::from_utf8_lossy(&output.stderr).into_owned()
}

#[test]
fn an_empty_list_is_refused() {
    let said = assert_refused(&build(&list("empty.txt", "")));
    assert!(said.contains("lists no municipality"), "{said}");
}

#[test]
fn a_list_of_comments_and_blank_lines_is_refused() {
    let path = list(
        "comments-only.txt",
        "# Example City\n\n   \n  # relation/1\n",
    );
    let said = assert_refused(&build(&path));
    assert!(said.contains("lists no municipality"), "{said}");
}

#[test]
fn a_list_of_comments_after_a_byte_order_mark_is_refused() {
    let path = list("bom-comments-only.txt", "\u{feff}# my list\n");
    let said = assert_refused(&build(&path));
    assert!(said.contains("lists no municipality"), "{said}");
}

#[test]
fn a_list_that_cannot_be_read_is_refused_by_its_path() {
    let said = assert_refused(&build(&scratch("no-such-list.txt")));
    assert!(said.contains("no-such-list.txt cannot be read"), "{said}");
}

#[test]
fn every_id_the_extract_lacks_is_named() {
    let path = list("lacking.txt", "relation/8\nrelation/1\nrelation/9\n");
    let said = assert_refused(&build(&path));
    assert!(said.contains("relation/8, relation/9"), "{said}");
}

#[test]
fn the_id_of_a_relation_that_is_no_administrative_boundary_is_refused() {
    let said = assert_refused(&build(&list("route.txt", "relation/2\n")));
    assert!(said.contains("boundary for: relation/2"), "{said}");
}

#[test]
fn every_name_no_administrative_boundary_has_is_reported_as_lacking() {
    let path = list(
        "lacking-name.txt",
        "Example Town\nExample City\nExample Line\nrelation/9\n",
    );
    let said = assert_refused(&build(&path));
    assert!(
        said.contains("for: Example Town, Example Line, relation/9"),
        "{said}"
    );
}

#[test]
fn a_name_several_boundaries_share_is_refused_with_the_id_of_each() {
    let said = assert_refused(&build(&list("shared-name.txt", "Twin Ward\n")));
    assert!(
        said.contains(
            "are named Twin Ward; list the one meant by its id:\n  \
             relation/3 (admin_level 8)\n  \
             relation/4 (no admin_level)\n"
        ),
        "{said}"
    );
}

#[test]
fn every_municipality_that_is_not_one_boundary_is_reported_at_once() {
    let path = list(
        "every-problem.txt",
        "Twin Ward\nExample Town\nExample City\nrelation/9\n",
    );
    let said = assert_refused(&build(&path));
    assert!(said.contains("for: Example Town, relation/9\n"), "{said}");
    assert!(said.contains("are named Twin Ward;"), "{said}");
}

#[test]
fn an_extract_osmium_cannot_read_is_refused_with_what_osmium_said() {
    let extract = scratch("no-such-extract.osm.pbf");
    let list = list("unreadable-extract.txt", "relation/1\n");
    let output = command(&extract, &list)
        .output()
        .expect("the command starts");
    let said = assert_refused(&output);
    assert!(
        said.contains("no-such-extract.osm.pbf': No such file or directory"),
        "{said}"
    );
}

#[test]
fn without_osmium_the_command_says_how_to_install_it() {
    let list = list("no-osmium.txt", "relation/1\n");
    let output = command(&EXTRACT, &list)
        .env("PATH", "")
        .output()
        .expect("the command starts");
    let said = assert_refused(&output);
    assert!(said.contains("`mise install`"), "{said}");
}

#[test]
fn a_boundary_that_lacks_a_way_is_refused_as_the_list_names_it() {
    let said = assert_refused(&build(&list("lacking-way.txt", "Example Village\n")));
    assert!(
        said.contains("osmium cannot assemble the boundary of: Example Village\n"),
        "{said}"
    );
}

#[test]
fn a_boundary_whose_ways_do_not_close_a_ring_is_refused() {
    let said = assert_refused(&build(&list("open-ring.txt", "relation/6\n")));
    assert!(
        said.contains("osmium cannot assemble the boundary of: relation/6\n"),
        "{said}"
    );
}

#[test]
fn every_boundary_that_is_not_whole_is_named() {
    let path = list(
        "not-whole.txt",
        "Example Village\nExample City\nrelation/6\n",
    );
    let said = assert_refused(&build(&path));
    assert!(
        said.contains("boundary of: Example Village, relation/6\n"),
        "{said}"
    );
}

/// Whether a boundary is whole is asked only of a list whose every
/// municipality is one boundary.
#[test]
fn a_municipality_that_is_not_one_boundary_is_reported_before_one_not_whole() {
    let path = list(
        "unmatched-and-not-whole.txt",
        "relation/9\nExample Village\n",
    );
    let said = assert_refused(&build(&path));
    assert!(said.contains("boundary for: relation/9\n"), "{said}");
    assert!(!said.contains("cannot assemble"), "{said}");
}

/// Example North shares an edge with Example City, and Example West lies apart
/// from both.
#[test]
fn the_objects_of_every_municipality_listed_are_written() {
    let written = built("three.txt", "Example City\nExample North\nExample West\n");
    for id in [100, 106, 107] {
        assert_eq!(times(&written, "node", id), 1, "node {id}");
    }
    assert_eq!(times(&written, "node", 108), 0, "node 108 lies in the gap");
}

/// Example East lies partly inside Example City, and Example City is listed
/// twice. osmium loses objects where the polygons it is given overlap.
#[test]
fn where_municipalities_overlap_each_object_is_written_once() {
    let written = built(
        "overlapping.txt",
        "Example City\nExample North\nExample West\nExample East\nrelation/1\n",
    );
    for id in [100, 106, 107, 109, 110] {
        assert_eq!(times(&written, "node", id), 1, "node {id}");
    }
}

/// A city may be listed with one of its own wards.
#[test]
fn a_municipality_listed_with_a_ward_inside_it_is_written_whole() {
    let written = built("ward.txt", "Example City\nInner Ward\n");
    for (osm_type, id) in [("node", 100), ("node", 101), ("way", 100)] {
        assert_eq!(times(&written, osm_type, id), 1, "{osm_type} {id}");
    }
}

#[test]
fn an_object_across_the_edge_two_municipalities_share_is_written_once() {
    let written = built("shared-edge.txt", "Example City\nExample North\n");
    assert_eq!(times(&written, "way", 103), 1, "way 103");
    assert_eq!(times(&written, "relation", 101), 1, "relation 101");
}

/// The relation of Example City has the ward's as a member, and the ward's the
/// quarter's, whose boundaries are no holes in it.
#[test]
fn the_objects_inside_the_boundaries_within_a_municipality_are_written() {
    let written = built("inner-boundaries.txt", "Example City\n");
    for (osm_type, id) in [("node", 100), ("node", 101), ("way", 100)] {
        assert_eq!(times(&written, osm_type, id), 1, "{osm_type} {id}");
    }
}

/// Merging these boundaries moves the corner by less than the precision of
/// OSM's coordinates, which must not put the node on it outside.
#[test]
fn a_tagged_node_on_a_corner_of_the_area_is_written() {
    let written = built(
        "corner.txt",
        "Example City\nExample North\nExample West\nExample East\n",
    );
    assert_eq!(times(&written, "node", 4), 1, "node 4 is a corner");
}

/// osmium keeps every node of a way that has one inside the area.
#[test]
fn a_tagged_node_outside_the_area_is_not_written_for_the_way_it_is_on() {
    let written = built("node-outside.txt", "Example City\n");
    assert_eq!(times(&written, "way", 105), 1, "way 105 crosses the edge");
    assert_eq!(times(&written, "node", 118), 0, "node 118 lies outside");
}

/// osmium keeps every ring of a multipolygon that has one inside the area.
#[test]
fn a_tagged_ring_outside_the_area_is_not_written_for_the_multipolygon_it_is_of() {
    let written = built("ring-outside.txt", "Example City\n");
    assert_eq!(times(&written, "way", 107), 0, "way 107 lies outside");
}

/// The geometry, as WKB, of the one feature built from the object of this type
/// and id.
fn geometry<'written>(written: &'written [Written], osm_type: &str, osm_id: i64) -> &'written [u8] {
    assert_eq!(times(written, osm_type, osm_id), 1, "{osm_type} {osm_id}");
    written
        .iter()
        .find(|feature| feature.osm_type == osm_type && feature.osm_id == osm_id)
        .map(|feature| feature.geometry.as_slice())
        .expect("it was just counted")
}

#[test]
fn a_way_with_one_node_inside_the_area_is_written_whole() {
    let written = built("way-across.txt", "Example City\n");
    // Little-endian, type 2 (LineString), two points, then x and y of each.
    let mut wkb = vec![1, 2, 0, 0, 0, 2, 0, 0, 0];
    for coordinate in [0.01_f64, 0.03, -0.01, 0.03] {
        wkb.extend(coordinate.to_le_bytes());
    }
    assert_eq!(geometry(&written, "way", 105), wkb, "way 105");
}

/// By osmium's default strategy, the ring outside would be missing from the
/// cut, and the multipolygon from the map.
#[test]
fn a_multipolygon_with_one_ring_inside_the_area_is_written_whole() {
    let written = built("multipolygon-across.txt", "Example City\n");
    // Little-endian, type 6 (MultiPolygon), two polygons.
    let two_polygons = [1, 6, 0, 0, 0, 2, 0, 0, 0];
    assert!(
        geometry(&written, "relation", 102).starts_with(&two_polygons),
        "relation 102 has a ring on each side of the edge"
    );
}

#[test]
fn the_tagged_objects_inside_one_municipality_are_written_with_their_metadata() {
    let path = list("one.txt", "Example City\n");
    let output = build(&path);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let written = written(&path);
    let objects: Vec<_> = written.iter().map(Written::object).collect();
    for object in [
        ("node", 100, 2, 1_614_834_367),
        ("way", 100, 3, 1_640_995_200),
    ] {
        assert!(
            objects.contains(&object),
            "{object:?} is not in {objects:?}"
        );
    }
}

#[test]
fn a_tagged_object_outside_the_municipality_is_not_written() {
    let path = list("outside.txt", "Example City\n");
    assert!(build(&path).status.success(), "the build failed");
    let written = written(&path);
    assert!(
        !written
            .iter()
            .any(|feature| feature.osm_type == "node" && feature.osm_id == 105),
        "node 105 lies outside Example City"
    );
}

/// An object without a version or a timestamp is written with 0 for each,
/// which no object in OSM has (A002).
#[test]
fn objects_without_a_version_or_a_timestamp_are_written_with_0_for_each() {
    let path = list("no-metadata.txt", "Example City\n");
    assert!(build(&path).status.success(), "the build failed");
    let written = written(&path);
    let objects: Vec<_> = written.iter().map(Written::object).collect();
    for object in [
        ("node", 101, 0, 0),
        ("way", 101, 0, 0),
        ("relation", 100, 0, 0),
    ] {
        assert!(
            objects.contains(&object),
            "{object:?} is not in {objects:?}"
        );
    }
}

/// A point is written as WKB in longitude and latitude, as `GeoParquet` has it.
#[test]
fn a_point_is_written_as_wkb_of_its_longitude_and_latitude() {
    let path = list("point.txt", "Example City\n");
    assert!(build(&path).status.success(), "the build failed");
    let written = written(&path);
    let bench = written
        .iter()
        .find(|feature| feature.osm_type == "node" && feature.osm_id == 100)
        .expect("node 100 is written");
    // Little-endian, type 1 (Point), then x and y.
    let mut wkb = vec![1, 1, 0, 0, 0];
    wkb.extend(0.05_f64.to_le_bytes());
    wkb.extend(0.05_f64.to_le_bytes());
    assert_eq!(bench.geometry, wkb, "node 100 lies at 0.05, 0.05");
}

/// The file says it is `GeoParquet`, and which column holds the geometry, as
/// tylertoo looks for: <https://geoparquet.org/releases/v1.1.0/>
#[test]
fn the_output_is_geoparquet_with_its_geometry_in_one_column() {
    let path = list("geo.txt", "Example City\n");
    assert!(build(&path).status.success(), "the build failed");
    let file = fs::File::open(output(&path)).expect("the command wrote its output");
    let reader = ParquetRecordBatchReaderBuilder::try_new(file).expect("the output is Parquet");
    let geo = reader
        .metadata()
        .file_metadata()
        .key_value_metadata()
        .and_then(|pairs| pairs.iter().find(|pair| pair.key == "geo"))
        .and_then(|pair| pair.value.as_deref())
        .expect("the output has GeoParquet's metadata");
    let geo: JsonValue = geo.parse().expect("GeoParquet's metadata is JSON");
    assert_eq!(geo["version"], "1.1.0", "{geo}");
    assert_eq!(geo["primary_column"], "geometry", "{geo}");
    assert_eq!(geo["columns"]["geometry"]["encoding"], "WKB", "{geo}");
}

/// The command says how many features it wrote, and where.
#[test]
fn the_command_reports_how_many_features_it_wrote_and_where() {
    let path = list("report.txt", "Example City\n");
    let output_of_build = build(&path);
    assert!(output_of_build.status.success(), "the build failed");
    let said = String::from_utf8_lossy(&output_of_build.stderr);
    let expected = format!(
        "wrote {} features to {}",
        written(&path).len(),
        output(&path).display()
    );
    assert!(said.contains(&expected), "{said}");
}

/// Outside Example City, osmium keeps node 118 and way 107, a closed way, which
/// it exports both as a line and as an area.
#[test]
fn the_command_reports_how_many_features_outside_the_area_it_left_out() {
    let output = build(&list("left-out.txt", "Example City\n"));
    assert!(output.status.success(), "the build failed");
    let said = String::from_utf8_lossy(&output.stderr);
    assert!(
        said.contains("left out 3 features with no node in the area\n"),
        "{said}"
    );
}

#[test]
fn an_output_that_cannot_be_written_is_refused_by_its_path() {
    let list = list("unwritable-output.txt", "Example City\n");
    let output_path = scratch("no-such-directory/map.parquet");
    let output = Command::new(env!("CARGO_BIN_EXE_osm-patina"))
        .arg("build")
        .arg("--extract")
        .arg(&*EXTRACT)
        .arg("--municipalities")
        .arg(&list)
        .arg("--output")
        .arg(&output_path)
        .output()
        .expect("the command starts");
    let said = assert_refused(&output);
    assert!(
        said.contains("no-such-directory/map.parquet cannot be written"),
        "{said}"
    );
}

/// A directory holding an `osmium` that passes every call through to the real
/// one, except the final export of the features, in whose place it runs the
/// shell commands `export`, where `$real` is the real one. Returns a `PATH`
/// that finds it first.
fn stub_export_path(name: &str, export: &str) -> std::ffi::OsString {
    let path_var = std::env::var_os("PATH").expect("the test has a PATH");
    let real = std::env::split_paths(&path_var)
        .map(|directory| directory.join("osmium"))
        .find(|candidate| candidate.is_file())
        .expect("osmium, which `mise install` installs, is on PATH");
    let directory = scratch(name);
    fs::create_dir_all(&directory).expect("the stub's directory is created");
    let stub = directory.join("osmium");
    let real = real.display();
    fs::write(
        &stub,
        format!(
            "#!/bin/sh\n\
             real='{real}'\n\
             for argument in \"$@\"; do\n\
             \tcase \"$argument\" in\n\
             \t--attributes=type,id,version,timestamp)\n\
             \t\t{export}\n\
             \t\texit;;\n\
             \tesac\n\
             done\n\
             exec \"$real\" \"$@\"\n"
        ),
    )
    .expect("the stub is written");
    fs::set_permissions(&stub, fs::Permissions::from_mode(0o755))
        .expect("the stub is made executable");
    let mut paths = vec![directory];
    paths.extend(std::env::split_paths(&path_var));
    std::env::join_paths(paths).expect("the stub's directory can join PATH")
}

/// A build that fails leaves what was at `--output` as it was.
#[test]
fn a_build_that_fails_leaves_the_earlier_output_as_it_was() {
    let path = list("failing-build.txt", "Example City\n");
    assert!(build(&path).status.success(), "the first build failed");
    let before = written(&path);
    assert!(!before.is_empty(), "the first build wrote no feature");
    let failing = command(&EXTRACT, &path)
        .env(
            "PATH",
            stub_export_path(
                "failing-export",
                "\"$real\" \"$@\" | head -n 3; \
                 echo 'stub osmium: the export broke off' >&2; exit 1",
            ),
        )
        .output()
        .expect("the command starts");
    let said = assert_refused(&failing);
    assert!(said.contains("stub osmium: the export broke off"), "{said}");
    assert_eq!(
        written(&path),
        before,
        "the failed build changed the earlier output"
    );
}

#[test]
fn an_exported_line_that_is_no_feature_is_reported_as_one() {
    let path = list("no-feature.txt", "Example City\n");
    let output = command(&EXTRACT, &path)
        .env("PATH", stub_export_path("no-feature", "echo '{}'"))
        .output()
        .expect("the command starts");
    let said = assert_refused(&output);
    assert!(
        said.contains("osmium exported a line that is not a feature: "),
        "{said}"
    );
}

/// The byte 255 is in no UTF-8 text.
#[test]
fn an_export_that_is_not_text_is_reported_as_unreadable() {
    let path = list("no-text.txt", "Example City\n");
    let output = command(&EXTRACT, &path)
        .env("PATH", stub_export_path("no-text", "printf '\\377\\n'"))
        .output()
        .expect("the command starts");
    let said = assert_refused(&output);
    assert!(said.contains("osmium's export cannot be read: "), "{said}");
}

/// A list that names a municipality twice, by name and by id, names one.
#[test]
fn a_municipality_named_twice_is_built_as_one() {
    let path = list("named-twice.txt", "Example City\nrelation/1\n");
    let output = build(&path);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        written(&path)
            .iter()
            .any(|feature| feature.osm_type == "node" && feature.osm_id == 100),
        "node 100 is not written"
    );
}
