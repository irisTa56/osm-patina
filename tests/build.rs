//! Runs the command that builds the archive, as a developer would.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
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

/// `osm-patina build` on the extract at `extract` and the list at `list`, with
/// the tests' own rules, writing beside the list.
fn command(extract: &Path, list: &Path) -> Command {
    let mut command = command_without_rules(extract, list);
    command.arg("--rules").arg("tests/fixtures/rules.toml");
    command
}

/// The same command, left to find its rules where it does by default.
fn command_without_rules(extract: &Path, list: &Path) -> Command {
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

/// The command run on the list `contents` with these rules, and the path of the
/// list. `name` names the files of both.
fn build_by(name: &str, rules: &str, contents: &str) -> (Output, PathBuf) {
    let path = list(&format!("{name}.txt"), contents);
    let rules_path = scratch(&format!("{name}.toml"));
    fs::write(&rules_path, rules).expect("the rules are written");
    let output = command_without_rules(&EXTRACT, &path)
        .arg("--rules")
        .arg(rules_path)
        .output()
        .expect("the command starts");
    (output, path)
}

/// The features the command writes for Example City with these rules.
fn built_by(name: &str, rules: &str) -> Vec<Written> {
    let (output, path) = build_by(name, rules, "Example City\n");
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
fn an_object_the_rules_do_not_include_is_not_written() {
    let written = built("not-included.txt", "Example City\n");
    assert_eq!(times(&written, "node", 125), 0, "node 125");
    assert_eq!(times(&written, "way", 115), 0, "way 115");
}

#[test]
fn a_relation_that_is_no_multipolygon_or_boundary_is_not_written() {
    let written = built("site.txt", "Example City\n");
    assert_eq!(
        times(&written, "relation", 103),
        0,
        "relation 103 is a site"
    );
}

/// The boundaries of Example City, of the two wards drawn with its ways, of the
/// ward inside it, and of the quarter inside that.
#[test]
fn an_administrative_boundary_is_not_written() {
    let written = built("no-boundary.txt", "Example City\n");
    for id in [1, 3, 4, 13, 14] {
        assert_eq!(times(&written, "relation", id), 0, "relation {id}");
    }
}

/// Relation 15 is a boundary and a park, as the boundary of a garden may be.
#[test]
fn an_administrative_boundary_with_a_tag_the_rules_include_is_written() {
    let written = built("boundary-and-park.txt", "Example City\n");
    assert_eq!(times(&written, "relation", 15), 1);
}

/// Ways 1 and 2 are the two halves of Example City's boundary, and way 2 is a
/// road as well.
#[test]
fn a_way_of_an_administrative_boundary_is_written_only_as_the_road_it_is() {
    let written = built("boundary-ways.txt", "Example City\n");
    assert_eq!(times(&written, "way", 1), 0, "way 1 is a boundary alone");
    let road = geometry(&written, "way", 2);
    assert_eq!(kind(road), "line", "way 2 is a road");
}

/// The tests' own rules with one key added and one removed bring in the one node
/// with the key added, take out the one with the key removed, and change no
/// other feature.
#[test]
fn a_change_to_the_rules_changes_which_features_are_written() {
    let rules = fs::read_to_string("tests/fixtures/rules.toml").expect("the rules are read");
    let changed = rules.replace("\"shop\"", "\"noexit\"");
    assert_ne!(
        changed, rules,
        "the tests' rules no longer name the key shop"
    );
    let before = built_by("rules-before", &rules);
    let after = built_by("rules-after", &changed);
    let only_in = |these: &[Written], those: &[Written]| -> Vec<(String, i64)> {
        these
            .iter()
            .filter(|feature| !those.contains(feature))
            .map(|feature| (feature.osm_type.clone(), feature.osm_id))
            .collect()
    };
    assert_eq!(
        only_in(&after, &before),
        [("node".to_owned(), 125)],
        "node 125 has the key noexit"
    );
    assert_eq!(
        only_in(&before, &after),
        [("node".to_owned(), 101)],
        "node 101 is the one shop that is not indoors"
    );
}

/// A rule may name a tag, which brings in that value of its key alone.
#[test]
fn a_rule_of_a_tag_includes_no_other_value_of_its_key() {
    let written = built_by(
        "tag-rule",
        "[include]\n\
         area_by_default = [\"amenity=bench\", \"shop=florist\"]\n\
         line_by_default = []\n",
    );
    assert_eq!(times(&written, "node", 100), 1, "node 100 is a bench");
    assert_eq!(times(&written, "node", 101), 0, "node 101 is a bakery");
}

#[test]
fn an_included_object_the_rules_exclude_is_not_written() {
    let written = built("excluded.txt", "Example City\n");
    assert_eq!(times(&written, "node", 134), 0, "node 134 is indoors");
    assert_eq!(times(&written, "way", 117), 0, "way 117 is indoors");
}

/// Node 135 is a bench with `indoor=no`, which `except` names.
#[test]
fn an_object_with_an_excepted_tag_is_written() {
    let written = built("excepted.txt", "Example City\n");
    assert_eq!(times(&written, "node", 135), 1, "node 135 is not indoors");
}

/// Node 135 is a bench with `indoor=no`, which these rules except from `indoor`
/// and not from `amenity=bench`.
#[test]
fn an_excepted_tag_takes_back_no_exclusion_by_another_key() {
    let written = built_by(
        "except-other-key",
        "[include]\n\
         area_by_default = [\"amenity\", \"shop\"]\n\
         line_by_default = []\n\
         [exclude]\n\
         any_of = [\"indoor\", \"amenity=bench\"]\n\
         except = [\"indoor=no\"]\n",
    );
    assert_eq!(times(&written, "node", 135), 0, "node 135 is a bench");
    assert_eq!(times(&written, "node", 101), 1, "node 101 is a bakery");
}

#[test]
fn rules_with_no_exclude_leave_nothing_included_out() {
    let written = built_by(
        "no-exclude",
        "[include]\narea_by_default = [\"shop\"]\nline_by_default = []\n",
    );
    assert_eq!(times(&written, "node", 134), 1, "node 134 is a shop");
}

/// Node 135 has `indoor=no`, which is an exception only where `except` names it.
#[test]
fn an_exclude_with_no_except_leaves_out_every_value_of_its_key() {
    let written = built_by(
        "no-except",
        "[include]\n\
         area_by_default = [\"amenity\", \"shop\"]\n\
         line_by_default = []\n\
         [exclude]\n\
         any_of = [\"indoor\"]\n",
    );
    assert_eq!(
        times(&written, "node", 135),
        0,
        "node 135 has an indoor tag"
    );
    assert_eq!(times(&written, "node", 101), 1, "node 101 has none");
}

/// The kind of geometry that WKB in little-endian order holds.
fn kind(wkb: &[u8]) -> &'static str {
    match wkb.get(..5) {
        Some([1, 2, 0, 0, 0]) => "line",
        Some([1, 6, 0, 0, 0]) => "area",
        _ => panic!("neither a line nor a multipolygon: {wkb:?}"),
    }
}

/// Asserts that `written` has each closed way inside Example City once, as what
/// its tags stand for.
fn assert_closed_ways_by_their_tags(written: &[Written]) {
    for (id, tagged, expected) in [
        (108, "a footway", "line"),
        (109, "a building", "area"),
        (110, "a fence around a meadow", "area"),
        (111, "a part of a building", "area"),
    ] {
        assert_eq!(
            kind(geometry(written, "way", id)),
            expected,
            "way {id} is {tagged}"
        );
    }
}

#[test]
fn a_closed_way_is_written_once_as_a_line_or_an_area_by_its_tags() {
    assert_closed_ways_by_their_tags(&built("closed-ways.txt", "Example City\n"));
}

#[test]
fn a_closed_way_that_says_whether_it_is_an_area_is_written_as_it_says() {
    let written = built("area-tag.txt", "Example City\n");
    let square = geometry(&written, "way", 112);
    assert_eq!(kind(square), "area", "way 112 has area=yes");
    let track = geometry(&written, "way", 113);
    assert_eq!(kind(track), "line", "way 113 has area=no");
}

/// Way 114 is a coastline and way 110 a meadow, whose keys are areas in these
/// rules but for some of their values.
#[test]
fn a_rule_of_a_tag_goes_before_the_rule_of_its_key() {
    let written = built_by(
        "tag-before-key",
        "[include]\n\
         area_by_default = [\"natural\", \"landuse\"]\n\
         line_by_default = [\"natural=cliff\", \"natural=coastline\", \"landuse=forest\"]\n",
    );
    let coastline = geometry(&written, "way", 114);
    assert_eq!(kind(coastline), "line", "way 114 is a coastline");
    let meadow = geometry(&written, "way", 110);
    assert_eq!(kind(meadow), "area", "way 110 is a meadow");
}

/// Way 108 is a footway, and way 110 a fence around a meadow, which these rules
/// do not name.
#[test]
fn a_rule_of_a_tag_makes_an_area_of_no_other_value_of_its_key() {
    let written = built_by(
        "area-tag-before-line-key",
        "[include]\n\
         area_by_default = [\"highway=footway\", \"barrier=hedge\"]\n\
         line_by_default = [\"highway\", \"barrier\", \"barrier=wall\"]\n",
    );
    let footway = geometry(&written, "way", 108);
    assert_eq!(kind(footway), "area", "way 108 is a footway");
    let fence = geometry(&written, "way", 110);
    assert_eq!(kind(fence), "line", "way 110 is a fence");
}

/// osmium takes an empty list of areas for one that every tag is in.
#[test]
fn rules_with_no_area_write_a_closed_way_as_a_line() {
    let written = built_by(
        "no-area",
        "[include]\narea_by_default = []\nline_by_default = [\"highway\"]\n",
    );
    assert_eq!(kind(geometry(&written, "way", 108)), "line", "way 108");
}

/// Run from the repository's root, the command finds the rules kept there.
#[test]
fn without_rules_given_the_command_builds_by_the_repository_s_own() {
    let path = list("own-rules.txt", "Example City\n");
    let output = command_without_rules(&EXTRACT, &path)
        .output()
        .expect("the command starts");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let written = written(&path);
    assert_eq!(times(&written, "way", 100), 1, "way 100 is a footway");
    assert_eq!(
        times(&written, "node", 125),
        0,
        "no rule names node 125's tag"
    );
    assert_eq!(times(&written, "node", 134), 0, "node 134 is indoors");
    assert_eq!(times(&written, "node", 135), 1, "node 135 is not indoors");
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

/// A build of a large area takes long enough to look stuck, so the command says
/// what it is doing as it starts on it, here seen among the calls to osmium
/// each stage makes.
#[test]
fn the_command_says_which_stage_it_starts() {
    let path = list("stages.txt", "Example City\n");
    let output = command(&EXTRACT, &path)
        .env(
            "PATH",
            stub_path(
                "stages",
                "--no-progress",
                "echo \"osmium $1\" >&2; \"$real\" \"$@\"",
            ),
        )
        .output()
        .expect("the command starts");
    let said = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{said}");
    let stages: Vec<&str> = said.lines().take(8).collect();
    assert_eq!(
        stages,
        [
            "reading the boundaries of the municipalities",
            "osmium tags-filter",
            "osmium tags-filter",
            "osmium export",
            "cutting the extract to the municipalities",
            "osmium extract",
            "reading the features of the municipalities",
            "osmium export",
        ],
        "{said}"
    );
}

/// Such as `head`, or a pager closed early.
#[test]
fn a_build_whose_messages_no_one_reads_to_the_end_still_writes_its_output() {
    let path = list("unread.txt", "Example City\n");
    let mut child = command(&EXTRACT, &path)
        .stderr(Stdio::piped())
        .spawn()
        .expect("the command starts");
    drop(child.stderr.take());
    let status = child.wait().expect("the command ends");
    assert!(status.success(), "{status}");
    assert!(!written(&path).is_empty(), "no feature is written");
}

/// Reading the features takes the longest, so the command also says how far it
/// has read. The features stand far outside Example City, so none is written.
#[test]
fn the_command_says_how_many_features_it_has_read_at_each_million() {
    let path = list("millions.txt", "Example City\n");
    let feature = r#"{"type":"Feature","geometry":{"type":"Point","coordinates":[9,9]},"properties":{"@type":"node","@id":1,"@version":1,"@timestamp":1}}"#;
    let output = command(&EXTRACT, &path)
        .env(
            "PATH",
            stub_export_path("millions", &format!("yes '{feature}' | head -n 1000001")),
        )
        .output()
        .expect("the command starts");
    let said = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{said}");
    let read: Vec<&str> = said
        .lines()
        .filter(|line| line.ends_with(" read"))
        .collect();
    assert_eq!(read, ["  1000000 read"], "{said}");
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

/// Outside Example City, osmium keeps node 118 and way 107.
#[test]
fn the_command_reports_how_many_features_outside_the_area_it_left_out() {
    let output = build(&list("left-out.txt", "Example City\n"));
    assert!(output.status.success(), "the build failed");
    let said = String::from_utf8_lossy(&output.stderr);
    assert!(
        said.contains("left out 2 features with no node in the area\n"),
        "{said}"
    );
}

/// Example West holds a bench, which the rules include, and its own boundary,
/// which they do not.
#[test]
fn the_command_reports_how_many_features_the_rules_left_out() {
    let output = build(&list("rules-left-out.txt", "Example West\n"));
    assert!(output.status.success(), "the build failed");
    let said = String::from_utf8_lossy(&output.stderr);
    assert!(
        said.contains("left out 1 features the rules do not include\n"),
        "{said}"
    );
}

/// Node 134 and way 117 are indoors. Node 136 is as well, but no rule includes
/// it.
#[test]
fn the_command_reports_how_many_included_features_the_rules_excluded() {
    let output = build(&list("rules-excluded.txt", "Example City\n"));
    assert!(output.status.success(), "the build failed");
    let said = String::from_utf8_lossy(&output.stderr);
    assert!(
        said.contains("left out 2 features the rules exclude\n"),
        "{said}"
    );
}

/// What the command says of rules it refuses.
fn refusal_of_rules(name: &str, rules: &str) -> String {
    let (output, _) = build_by(name, rules, "Example City\n");
    assert_refused(&output)
}

#[test]
fn rules_that_cannot_be_read_are_refused_by_their_path() {
    let path = list("no-rules.txt", "Example City\n");
    let output = command_without_rules(&EXTRACT, &path)
        .args(["--rules", "no-such-rules.toml"])
        .output()
        .expect("the command starts");
    let said = assert_refused(&output);
    assert!(said.contains("no-such-rules.toml cannot be read"), "{said}");
}

/// A list whose name is misspelt would otherwise go unread.
#[test]
fn rules_with_an_item_the_program_does_not_know_are_refused_by_its_name() {
    let said = refusal_of_rules(
        "unknown-item",
        "[include]\n\
         area_by_default = [\"building\"]\n\
         line_by_default = []\n\
         lines_by_default = [\"highway\"]\n",
    );
    assert!(said.contains("unknown-item.toml"), "{said}");
    assert!(said.contains("unknown field `lines_by_default`"), "{said}");
}

#[test]
fn an_exclude_that_does_not_say_what_to_leave_out_is_refused() {
    let said = refusal_of_rules(
        "empty-exclude",
        "[include]\n\
         area_by_default = [\"building\"]\n\
         line_by_default = []\n\
         [exclude]\n",
    );
    assert!(said.contains("missing field `any_of`"), "{said}");
}

/// An `except` that is misspelt would otherwise go unread, and the features it
/// names be left out.
#[test]
fn an_exclude_with_an_item_the_program_does_not_know_is_refused_by_its_name() {
    let said = refusal_of_rules(
        "unknown-exclude-item",
        "[include]\n\
         area_by_default = [\"building\"]\n\
         line_by_default = []\n\
         [exclude]\n\
         any_of = [\"indoor\"]\n\
         exept = [\"indoor=no\"]\n",
    );
    assert!(said.contains("unknown field `exept`"), "{said}");
}

#[test]
fn rules_that_include_nothing_are_refused() {
    let said = refusal_of_rules(
        "nothing-included",
        "[include]\narea_by_default = []\nline_by_default = []\n",
    );
    assert!(
        said.contains("nothing-included.toml includes no key or tag"),
        "{said}"
    );
}

#[test]
fn rules_with_one_key_or_tag_in_both_lists_are_refused_by_it() {
    let said = refusal_of_rules(
        "both-lists",
        "[include]\n\
         area_by_default = [\"building\", \"natural\", \"natural=cliff\"]\n\
         line_by_default = [\"highway\", \"natural=cliff\", \"building\"]\n",
    );
    assert!(
        said.contains("both-lists.toml has in both lists: building, natural=cliff\n"),
        "{said}"
    );
}

/// `indoor=no` is an exception to `indoor`. The others name a key that is not in
/// `any_of`, one that is there by another tag alone, a key and no tag of it, and
/// a tag that `any_of` names itself.
#[test]
fn an_except_entry_that_is_no_exception_to_a_key_is_refused_by_it() {
    let said = refusal_of_rules(
        "no-exception",
        "[include]\n\
         area_by_default = [\"building\"]\n\
         line_by_default = []\n\
         [exclude]\n\
         any_of = [\"indoor\", \"level=1\", \"indoor=room\"]\n\
         except = [\"indoor=no\", \"outdoor=yes\", \"level=2\", \"indoor\", \"indoor=room\"]\n",
    );
    assert!(
        said.contains(
            "no-exception.toml has in `except` what is not a tag of a key in `any_of`, \
             or is in `any_of` itself: outdoor=yes, level=2, indoor, indoor=room\n"
        ),
        "{said}"
    );
}

/// osmium reads these as more than a key and a value: `building,shop` as either
/// key, `building*` as every key that starts so.
#[test]
fn a_rule_that_is_not_one_key_or_one_tag_is_refused_by_it() {
    for (name, rule) in [
        ("comma", "building,shop"),
        ("asterisk", "building*"),
        ("exclamation-mark", "building!=yes"),
        ("no-key", "=yes"),
        ("no-value", "building="),
        ("empty", ""),
        ("comma-in-value", "natural=cliff,coastline"),
        ("asterisk-in-value", "natural=*"),
        ("two-equals", "natural=cliff=coastline"),
    ] {
        let said = refusal_of_rules(
            &format!("rule-{name}"),
            &format!("[include]\narea_by_default = [\"{rule}\"]\nline_by_default = []\n"),
        );
        assert!(
            said.contains(&format!("`{rule}` is not one key or one tag")),
            "{said}"
        );
    }
}

/// The rules may be refused or read without the space: either way, no build
/// succeeds without what the entry names.
#[test]
fn a_rule_with_a_space_around_its_key_or_value_is_not_silently_ignored() {
    for (name, entry, way) in [
        ("after-key", "building ", 109),
        ("before-key", " building", 109),
        ("before-equals", "natural =coastline", 114),
        ("after-equals", "natural= coastline", 114),
    ] {
        let (output, path) = build_by(
            &format!("space-{name}"),
            &format!("[include]\narea_by_default = [\"{entry}\"]\nline_by_default = []\n"),
            "Example City\n",
        );
        let said = String::from_utf8_lossy(&output.stderr);
        if output.status.success() {
            assert_eq!(
                times(&written(&path), "way", way),
                1,
                "the build succeeded without way {way}, which `{entry}` names: {said}"
            );
        } else {
            assert!(
                said.contains(entry),
                "the refusal does not name `{entry}`: {said}"
            );
        }
    }
}

/// Way 116, a building inside Example West, crosses itself.
#[test]
fn the_command_reports_how_many_objects_osmium_left_out_with_geometry_errors() {
    let path = list("geometry-errors.txt", "Example West\n");
    let output = build(&path);
    assert!(output.status.success(), "the build failed");
    assert_eq!(times(&written(&path), "way", 116), 0, "way 116");
    let said = String::from_utf8_lossy(&output.stderr);
    assert!(
        said.contains("osmium left out 1 objects with geometry errors\n"),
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

/// A `PATH` as [`stub_path`] returns, whose `osmium` runs `export` in place of
/// the final export of the features.
fn stub_export_path(name: &str, export: &str) -> std::ffi::OsString {
    stub_path(name, "--attributes=type,id,version,timestamp", export)
}

/// A directory holding an `osmium` that passes every call through to the real
/// one, except those with `argument` among their arguments, in whose place it
/// runs the shell commands `instead`, where `$real` is the real one. Returns a
/// `PATH` that finds it first.
fn stub_path(name: &str, argument: &str, instead: &str) -> std::ffi::OsString {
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
             \t{argument})\n\
             \t\t{instead}\n\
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

/// What the command says of a build of Example City in which osmium says
/// `warning` where `argument` is among its arguments, and does its work.
fn said_with_a_warning(name: &str, argument: &str, warning: &str) -> String {
    let path = list(&format!("{name}.txt"), "Example City\n");
    let output = command(&EXTRACT, &path)
        .env(
            "PATH",
            stub_path(
                name,
                argument,
                &format!("echo '{warning}' >&2; \"$real\" \"$@\""),
            ),
        )
        .output()
        .expect("the command starts");
    let said = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(output.status.success(), "{said}");
    said
}

#[test]
fn what_osmium_warns_of_while_it_cuts_the_extract_is_passed_on() {
    let said = said_with_a_warning(
        "warning-cut",
        "--strategy=smart",
        "WARNING: the stub cut with a warning",
    );
    assert!(
        said.contains("\nWARNING: the stub cut with a warning\n"),
        "{said}"
    );
}

/// The geometry errors osmium reports are counted instead, so they are not
/// passed on.
#[test]
fn what_osmium_warns_of_while_it_exports_the_features_is_passed_on() {
    let said = said_with_a_warning(
        "warning-export",
        "--attributes=type,id,version,timestamp",
        "WARNING: the stub exported with a warning",
    );
    assert!(
        said.contains("\nWARNING: the stub exported with a warning\n"),
        "{said}"
    );
    assert!(!said.contains("Geometry error: "), "{said}");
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
