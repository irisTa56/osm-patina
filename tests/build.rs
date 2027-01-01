//! Runs the command that builds the archive, as a developer would.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::LazyLock;

use arrow_array::cast::AsArray;
use arrow_array::types::Int64Type;
use geo::{Distance, Euclidean, Translate};
use geo_types::{Geometry, LineString, Point, Polygon};
use mvt_reader::Reader;
use mvt_reader::feature::Value;
use parquet::arrow::arrow_reader::ParquetRecordBatchReader;
use pmtiles::{PmTilesReader, TileCoord};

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
    list.with_extension("pmtiles")
}

/// The zoom at which the archive holds every feature.
const CLOSEST: u8 = 16;

/// How many steps a tile's grid has to a side.
const EXTENT: u32 = 65_536;

/// A feature as the archive holds it at the closest zoom: its object's type,
/// id, version, and timestamp in seconds since 1970, and the piece of it each
/// tile holds, in steps of the grid from the map's north-western corner.
#[derive(Debug, PartialEq)]
struct Written {
    osm_type: String,
    osm_id: i64,
    version: i64,
    timestamp: i64,
    pieces: Vec<Piece>,
}

/// What one tile holds of a feature.
#[derive(Debug, PartialEq)]
struct Piece {
    tile: (u32, u32),
    geometry: Geometry<f64>,
}

impl Written {
    /// The type, id, version, and timestamp of the feature.
    fn object(&self) -> (&str, i64, i64, i64) {
        (&self.osm_type, self.osm_id, self.version, self.timestamp)
    }

    /// How many times the tile that holds it most often holds it, which is
    /// once for a feature written once, however many tiles it reaches.
    fn times(&self) -> usize {
        let mut times: BTreeMap<(u32, u32), usize> = BTreeMap::new();
        for piece in &self.pieces {
            *times.entry(piece.tile).or_default() += 1;
        }
        times.into_values().max().unwrap_or(0)
    }

    /// What the feature is drawn as.
    fn kind(&self) -> &'static str {
        let mut kinds: Vec<_> = self.pieces.iter().map(Piece::kind).collect();
        kinds.dedup();
        match kinds[..] {
            [kind] => kind,
            _ => panic!("the pieces are not of one kind: {kinds:?}"),
        }
    }

    /// Whether the tile at `at`, a longitude and a latitude, holds a vertex of
    /// the feature there.
    fn has_vertex(&self, at: (f64, f64)) -> bool {
        let at = on_grid(at);
        self.pieces_at(at)
            .flat_map(Piece::vertices)
            .any(|vertex| Euclidean.distance(vertex, at) <= STEP)
    }

    /// Whether the feature's line or outline passes through `at`, a longitude
    /// and a latitude, in the tile there.
    fn passes(&self, at: (f64, f64)) -> bool {
        let at = on_grid(at);
        self.pieces_at(at)
            .flat_map(Piece::lines)
            .any(|line| Euclidean.distance(&at, line) <= STEP)
    }

    /// The pieces the tile at `at`, a point on the grid, holds.
    fn pieces_at(&self, at: Point<f64>) -> impl Iterator<Item = &Piece> {
        let side = f64::from(EXTENT);
        self.pieces.iter().filter(move |piece| {
            let holds = |tile: u32, at: f64| {
                let start = f64::from(tile) * side;
                (start..start + side).contains(&at)
            };
            holds(piece.tile.0, at.x()) && holds(piece.tile.1, at.y())
        })
    }
}

impl Piece {
    fn kind(&self) -> &'static str {
        match self.geometry {
            Geometry::Point(_) | Geometry::MultiPoint(_) => "point",
            Geometry::LineString(_) | Geometry::MultiLineString(_) => "line",
            Geometry::Polygon(_) | Geometry::MultiPolygon(_) => "area",
            _ => panic!("no feature of a tile is {:?}", self.geometry),
        }
    }

    /// The lines of the piece, or the rings of its areas.
    fn lines(&self) -> Vec<&LineString<f64>> {
        fn rings(area: &Polygon<f64>) -> impl Iterator<Item = &LineString<f64>> {
            std::iter::once(area.exterior()).chain(area.interiors())
        }
        match &self.geometry {
            Geometry::LineString(line) => vec![line],
            Geometry::MultiLineString(lines) => lines.iter().collect(),
            Geometry::Polygon(area) => rings(area).collect(),
            Geometry::MultiPolygon(areas) => areas.iter().flat_map(rings).collect(),
            _ => Vec::new(),
        }
    }

    fn vertices(&self) -> Vec<Point<f64>> {
        match &self.geometry {
            Geometry::Point(point) => vec![*point],
            Geometry::MultiPoint(points) => points.iter().copied().collect(),
            _ => self
                .lines()
                .into_iter()
                .flat_map(LineString::points)
                .collect(),
        }
    }
}

/// How far from its place on the map a vertex may be drawn, in steps of the
/// grid: it is moved to a corner of the step it falls in.
const STEP: f64 = 1.5;

/// The place on the grid of a longitude and a latitude, by the projection web
/// maps are drawn in: <https://wiki.openstreetmap.org/wiki/Slippy_map_tilenames>
fn on_grid((longitude, latitude): (f64, f64)) -> Point<f64> {
    let side = f64::from(EXTENT) * f64::from(1_u32 << CLOSEST);
    let y = latitude.to_radians().tan().asinh() / std::f64::consts::PI;
    Point::new((longitude + 180.0) / 360.0 * side, (1.0 - y) / 2.0 * side)
}

/// The archive the command run on the list at `list` wrote.
fn archive(list: &Path) -> PmTilesReader<fs::File> {
    PmTilesReader::new_with_path(output(list)).expect("the command wrote an archive")
}

/// The tiles an archive holds.
fn tiles(archive: &PmTilesReader<fs::File>) -> Vec<TileCoord> {
    archive
        .entries()
        .flat_map(|entry| {
            let entry = entry.expect("the archive lists its tiles");
            entry.iter_coords().map(TileCoord::from).collect::<Vec<_>>()
        })
        .collect()
}

/// The features the command run on the list at `list` wrote, read from the
/// tiles of the closest zoom, the pieces of each joined.
fn written(list: &Path) -> Vec<Written> {
    let archive = archive(list);
    let mut written: BTreeMap<(String, i64, i64, i64), Vec<Piece>> = BTreeMap::new();
    for tile in tiles(&archive) {
        if tile.z() != CLOSEST {
            continue;
        }
        let bytes = archive
            .get_tile_decompressed(tile)
            .expect("the tile can be read")
            .expect("the archive holds the tile it lists");
        let reader = Reader::new(bytes.to_vec()).expect("the tile is a vector tile");
        for layer in reader.get_layer_metadata().expect("the tile has layers") {
            assert_eq!(layer.extent, EXTENT, "the steps of the grid to a side");
            assert_eq!(layer.name, "features", "the layer the map looks for");
            for feature in reader
                .get_features_as::<f64>(layer.layer_index)
                .expect("the layer can be read")
            {
                let properties = feature.properties.expect("the feature has properties");
                let integer = |name: &str| match properties.get(name) {
                    Some(Value::Int(value)) => *value,
                    other => panic!("{name} is {other:?}"),
                };
                let Some(Value::String(osm_type)) = properties.get("osm_type") else {
                    panic!("a feature has no osm_type: {properties:?}");
                };
                let object = (
                    osm_type.clone(),
                    integer("osm_id"),
                    integer("version"),
                    integer("timestamp"),
                );
                let corner = [tile.x(), tile.y()].map(|side| f64::from(side) * f64::from(EXTENT));
                written.entry(object).or_default().push(Piece {
                    tile: (tile.x(), tile.y()),
                    geometry: feature.geometry.translate(corner[0], corner[1]),
                });
            }
        }
    }
    written
        .into_iter()
        .map(|((osm_type, osm_id, version, timestamp), pieces)| Written {
            osm_type,
            osm_id,
            version,
            timestamp,
            pieces,
        })
        .collect()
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
        .map(Written::times)
        .sum()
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

/// The one feature built from the object of this type and id.
fn feature<'written>(
    written: &'written [Written],
    osm_type: &str,
    osm_id: i64,
) -> &'written Written {
    assert_eq!(times(written, osm_type, osm_id), 1, "{osm_type} {osm_id}");
    written
        .iter()
        .find(|feature| feature.osm_type == osm_type && feature.osm_id == osm_id)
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
    let road = feature(&written, "way", 2);
    assert_eq!(road.kind(), "line", "way 2 is a road");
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
            feature(written, "way", id).kind(),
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
    let square = feature(&written, "way", 112);
    assert_eq!(square.kind(), "area", "way 112 has area=yes");
    let track = feature(&written, "way", 113);
    assert_eq!(track.kind(), "line", "way 113 has area=no");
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
    let coastline = feature(&written, "way", 114);
    assert_eq!(coastline.kind(), "line", "way 114 is a coastline");
    let meadow = feature(&written, "way", 110);
    assert_eq!(meadow.kind(), "area", "way 110 is a meadow");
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
    let footway = feature(&written, "way", 108);
    assert_eq!(footway.kind(), "area", "way 108 is a footway");
    let fence = feature(&written, "way", 110);
    assert_eq!(fence.kind(), "line", "way 110 is a fence");
}

/// osmium takes an empty list of areas for one that every tag is in.
#[test]
fn rules_with_no_area_write_a_closed_way_as_a_line() {
    let written = built_by(
        "no-area",
        "[include]\narea_by_default = []\nline_by_default = [\"highway\"]\n",
    );
    assert_eq!(feature(&written, "way", 108).kind(), "line", "way 108");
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
    let way = feature(&written, "way", 105);
    for node in [(0.01, 0.03), (-0.01, 0.03)] {
        assert!(way.has_vertex(node), "way 105 lacks its node at {node:?}");
    }
}

/// Way 118 bends by 5.6 cm at node 138.
#[test]
fn a_way_keeps_a_node_almost_on_the_line_between_its_neighbours() {
    let written = built("bend.txt", "Example City\n");
    let way = feature(&written, "way", 118);
    for node in [(0.07, 0.015), (0.071, 0.015_000_5), (0.072, 0.015)] {
        assert!(way.has_vertex(node), "way 118 lacks its node at {node:?}");
    }
}

/// By osmium's default strategy, the ring outside would be missing from the
/// cut, and the multipolygon from the map.
#[test]
fn a_multipolygon_with_one_ring_inside_the_area_is_written_whole() {
    let written = built("multipolygon-across.txt", "Example City\n");
    let wood = feature(&written, "relation", 102);
    for ring in [
        [(0.01, 0.06), (0.02, 0.06), (0.02, 0.07)],
        [(-0.06, 0.06), (-0.04, 0.06), (-0.04, 0.07)],
    ] {
        for node in ring {
            assert!(
                wood.passes(node),
                "relation 102 has a ring on each side of the edge, one through {node:?}"
            );
        }
    }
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

#[test]
fn the_archive_holds_tiles_from_zoom_10_to_16() {
    let path = list("zooms.txt", "Example City\n");
    assert!(build(&path).status.success(), "the build failed");
    let zooms: BTreeSet<u8> = tiles(&archive(&path)).iter().map(TileCoord::z).collect();
    assert_eq!(zooms, (10..=CLOSEST).collect(), "the zooms");
}

#[test]
fn no_tile_holds_a_feature_twice() {
    let written = built("once.txt", "Example City\nExample North\nExample West\n");
    for feature in &written {
        assert_eq!(feature.times(), 1, "{:?}", feature.object());
    }
}

/// Way 105 runs due west over several tiles.
#[test]
fn a_way_is_drawn_in_every_tile_it_crosses() {
    let written = built("crossed-tiles.txt", "Example City\n");
    let way = feature(&written, "way", 105);
    let mut crossed = BTreeSet::new();
    for step in -99..100 {
        let at = (f64::from(step) / 10_000.0, 0.03);
        assert!(way.passes(at), "way 105 is not drawn at {at:?}");
        crossed.extend(way.pieces_at(on_grid(at)).map(|piece| piece.tile));
    }
    assert!(crossed.len() > 2, "way 105 crosses only {crossed:?}");
}

#[test]
fn a_point_is_written_at_its_longitude_and_latitude() {
    let written = built("point.txt", "Example City\n");
    let bench = feature(&written, "node", 100);
    assert_eq!(bench.kind(), "point", "node 100 is a bench");
    assert!(bench.has_vertex((0.05, 0.05)), "{bench:?}");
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
    let stages: Vec<&str> = said.lines().take(10).collect();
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
            "building the tiles",
            "reading zoom 16 back",
        ],
        "{said}"
    );
}

/// The tiles may take long, so the command says so before it runs tylertoo.
#[test]
fn the_command_says_that_it_builds_the_tiles_before_it_does() {
    let path = list("tiles-stage.txt", "Example City\n");
    let output = command(&EXTRACT, &path)
        .env(
            "PATH",
            stub_path_of(
                "tylertoo",
                "tiles-stage",
                "tiles",
                "echo stub tiles >&2; exit 1",
            ),
        )
        .output()
        .expect("the command starts");
    let said = assert_refused(&output);
    assert!(
        said.contains("\nbuilding the tiles\ntylertoo failed (exit status: 1): stub tiles\n"),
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
/// has read. All but the last stand far outside Example City.
#[test]
fn the_command_says_how_many_features_it_has_read_at_each_million() {
    let path = list("millions.txt", "Example City\n");
    let feature = |at: f64| {
        format!(
            r#"{{"type":"Feature","geometry":{{"type":"Point","coordinates":[{at},{at}]}},"properties":{{"@type":"node","@id":1,"@version":1,"@timestamp":1,"amenity":"bench"}}}}"#
        )
    };
    let output = command(&EXTRACT, &path)
        .env(
            "PATH",
            stub_export_path(
                "millions",
                &format!(
                    "yes '{}' | head -n 1000000; echo '{}'",
                    feature(9.0),
                    feature(0.05)
                ),
            ),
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
    let output_path = scratch("no-such-directory/map.pmtiles");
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
        said.contains("no-such-directory/map.pmtiles cannot be written"),
        "{said}"
    );
    assert!(!said.contains("cutting the extract"), "{said}");
}

/// A `PATH` as [`stub_path`] returns, whose `osmium` runs `export` in place of
/// the final export of the features.
fn stub_export_path(name: &str, export: &str) -> std::ffi::OsString {
    stub_path(name, "--attributes=type,id,version,timestamp", export)
}

/// A `PATH` as [`stub_path_of`] returns, for `osmium`.
fn stub_path(name: &str, argument: &str, instead: &str) -> std::ffi::OsString {
    stub_path_of("osmium", name, argument, instead)
}

/// A directory holding a `program` that passes every call through to the real
/// one, except those with `argument` among their arguments, in whose place it
/// runs the shell commands `instead`, where `$real` is the real one. Returns a
/// `PATH` that finds it first.
fn stub_path_of(program: &str, name: &str, argument: &str, instead: &str) -> std::ffi::OsString {
    let path_var = std::env::var_os("PATH").expect("the test has a PATH");
    let real = std::env::split_paths(&path_var)
        .map(|directory| directory.join(program))
        .find(|candidate| candidate.is_file())
        .expect("the program, which `mise install` installs, is on PATH");
    let directory = scratch(name);
    fs::create_dir_all(&directory).expect("the stub's directory is created");
    let stub = directory.join(program);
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

#[test]
fn where_tylertoo_fails_the_earlier_output_is_left_as_it_was() {
    let path = list("failing-tiles.txt", "Example City\n");
    assert!(build(&path).status.success(), "the first build failed");
    let before = fs::read(output(&path)).expect("the first build wrote an archive");
    // It fails with half an archive written to the last of its arguments.
    let failing = command(&EXTRACT, &path)
        .env(
            "PATH",
            stub_path_of(
                "tylertoo",
                "failing-tiles",
                "tiles",
                "for last in \"$@\"; do :; done; echo half > \"$last\"; \
                 echo 'stub tylertoo: broke off' >&2; exit 1",
            ),
        )
        .output()
        .expect("the command starts");
    let said = assert_refused(&failing);
    assert!(
        said.contains("tylertoo failed (exit status: 1): stub tylertoo: broke off"),
        "{said}"
    );
    let after = fs::read(output(&path)).expect("the archive is still there");
    assert!(after == before, "the failed build changed the archive");
}

#[test]
fn where_a_signal_kills_tylertoo_the_signal_is_named() {
    let path = list("killed-tiles.txt", "Example City\n");
    let killed = command(&EXTRACT, &path)
        .env(
            "PATH",
            stub_path_of("tylertoo", "killed-tiles", "tiles", "kill -9 $$"),
        )
        .output()
        .expect("the command starts");
    let said = assert_refused(&killed);
    assert!(said.contains("signal: 9"), "{said}");
}

#[test]
fn an_output_that_is_a_directory_is_refused_before_the_extract_is_cut() {
    let path = list("directory-output.txt", "Example City\n");
    fs::create_dir_all(output(&path)).expect("the directory is created");
    let refused = build(&path);
    let said = assert_refused(&refused);
    assert!(said.contains("cannot be written"), "{said}");
    assert!(!said.contains("cutting the extract"), "{said}");
}

/// What a build keeps on disk while it works is cut from the area, and as large
/// as the map.
#[test]
fn a_build_leaves_no_file_but_its_output_whether_or_not_it_fails() {
    let directory = scratch("leftovers");
    let _ = fs::remove_dir_all(&directory);
    let temporary = directory.join("tmp");
    fs::create_dir_all(&temporary).expect("the directories are created");
    let path = list("leftovers/list.txt", "Example City\n");
    let left = || -> Vec<String> {
        let mut names: Vec<_> = [&directory, &temporary]
            .into_iter()
            .flat_map(|directory| fs::read_dir(directory).expect("the directory is read"))
            .map(|entry| entry.expect("the entry is read").file_name())
            .map(|name| name.to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    };
    let failing = command(&EXTRACT, &path)
        .env("TMPDIR", &temporary)
        .env(
            "PATH",
            stub_path_of("tylertoo", "leftovers-stub", "tiles", "exit 1"),
        )
        .output()
        .expect("the command starts");
    assert_refused(&failing);
    assert_eq!(left(), ["list.txt", "tmp"], "after a build that failed");
    let built = command(&EXTRACT, &path)
        .env("TMPDIR", &temporary)
        .output()
        .expect("the command starts");
    assert!(built.status.success(), "the build failed");
    assert_eq!(left(), ["list.pmtiles", "list.txt", "tmp"], "after a build");
}

/// The extract is cut only where the tiles can then be built, since cutting a
/// large area takes long.
#[test]
fn without_tylertoo_the_command_says_how_to_install_it_before_it_cuts() {
    let path = list("no-tylertoo.txt", "Example City\n");
    // Passes every call through, and leaves its directory with osmium alone.
    stub_path("no-tylertoo", "no-such-argument", "");
    let output = command(&EXTRACT, &path)
        .env("PATH", scratch("no-tylertoo"))
        .output()
        .expect("the command starts");
    let said = assert_refused(&output);
    assert!(
        said.contains("tylertoo, which `mise install` installs, cannot be run"),
        "{said}"
    );
    assert!(!said.contains("cutting the extract"), "{said}");
}

/// No feature of the fixture has the key `aeroway`.
#[test]
fn a_build_with_no_feature_to_write_is_refused_with_what_was_left_out() {
    let path = list("no-feature-left.txt", "Example City\n");
    fs::write(output(&path), "an earlier archive").expect("the file is written");
    let (refused, path) = build_by(
        "no-feature-left",
        "[include]\narea_by_default = []\nline_by_default = [\"aeroway\"]\n",
        "Example City\n",
    );
    let said = assert_refused(&refused);
    assert!(
        said.contains("no feature is left to build the map from\n"),
        "{said}"
    );
    assert!(
        said.contains(" features the rules do not include\n"),
        "{said}"
    );
    let after = fs::read(output(&path)).expect("the earlier archive is still there");
    assert_eq!(after, b"an earlier archive", "the earlier archive changed");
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
fn what_tylertoo_warns_of_while_it_builds_the_tiles_is_passed_on() {
    let path = list("warning-tiles.txt", "Example City\n");
    let output = command(&EXTRACT, &path)
        .env(
            "PATH",
            stub_path_of(
                "tylertoo",
                "warning-tiles",
                "tiles",
                "echo 'WARN: the stub built with a warning' >&2; \"$real\" \"$@\"",
            ),
        )
        .output()
        .expect("the command starts");
    let said = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{said}");
    assert!(
        said.contains("\nWARN: the stub built with a warning\n"),
        "{said}"
    );
}

/// A build of Example City for which tylertoo builds the tiles and reports
/// `report`, and the path of its list.
fn build_reported(name: &str, report: &str) -> (Output, PathBuf) {
    build_leaving_report(name, &format!("echo '{report}' > \"$report\""))
}

/// A build of Example City for which tylertoo builds the tiles, after which the
/// shell commands `leave` run, where `$report` is the path of its report. With
/// it comes the path of its list.
fn build_leaving_report(name: &str, leave: &str) -> (Output, PathBuf) {
    let path = list(&format!("{name}.txt"), "Example City\n");
    fs::write(output(&path), "an earlier archive").expect("the file is written");
    let output = command(&EXTRACT, &path)
        .env(
            "PATH",
            stub_path_of(
                "tylertoo",
                name,
                "tiles",
                &format!(
                    "\"$real\" \"$@\" || exit; \
                     for argument in \"$@\"; do \
                     [ \"$before\" = --report ] && report=\"$argument\"; \
                     before=\"$argument\"; done; {leave}"
                ),
            ),
        )
        .output()
        .expect("the command starts");
    (output, path)
}

/// The settings leave tylertoo no reason to do either, so where it does, the
/// map is not what the settings are chosen for.
#[test]
fn features_tylertoo_merged_or_left_out_for_a_tile_s_size_are_warned_of() {
    let (output, path) = build_reported(
        "merged",
        r#"{"export":{"merged_features":3,"valve_dropped_features":0}}"#,
    );
    let said = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{said}");
    assert!(
        said.contains("\nwarning: tylertoo merged features 3 times"),
        "{said}"
    );
    assert!(!said.contains("for a tile's size"), "{said}");
    assert!(!written(&path).is_empty(), "no feature is written");

    let (output, _) = build_reported(
        "dropped",
        r#"{"export":{"merged_features":0,"valve_dropped_features":5}}"#,
    );
    let said = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{said}");
    assert!(
        said.contains("\nwarning: tylertoo left features out for a tile's size 5 times"),
        "{said}"
    );
    assert!(!said.contains("merged"), "{said}");
}

#[test]
fn a_build_as_the_settings_have_it_warns_of_nothing() {
    let output = build(&list("as-set.txt", "Example City\n"));
    let said = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{said}");
    assert!(!said.to_lowercase().contains("warn"), "{said}");
}

/// tylertoo expects features near each other to follow each other, and warns
/// where they do not. It judges only some 500 features and more, so osmium is
/// made to export that many benches, each far from the one before it.
#[test]
fn features_exported_in_no_order_of_place_are_built_without_a_warning() {
    let path = list("scattered.txt", "Example City\n");
    let benches: Vec<String> = (0..1000_u32)
        .map(|id| {
            let along = |step: u32| f64::from(id * step % 1000 + 1) / 10_100.0;
            format!(
                "{{\"type\":\"Feature\",\"geometry\":{{\"type\":\"Point\",\"coordinates\":[{},{}]}},\
                 \"properties\":{{\"@type\":\"node\",\"@id\":{},\"@version\":1,\"@timestamp\":1,\
                 \"amenity\":\"bench\"}}}}",
                along(383),
                along(617),
                id + 1
            )
        })
        .collect();
    let export = scratch("scattered.geojsonseq");
    fs::write(&export, benches.join("\n")).expect("the features are written");
    let output = command(&EXTRACT, &path)
        .env(
            "PATH",
            stub_export_path("scattered", &format!("cat '{}'", export.display())),
        )
        .output()
        .expect("the command starts");
    let said = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{said}");
    assert!(!said.to_lowercase().contains("warn"), "{said}");
    assert_eq!(written(&path).len(), 1000, "the benches written");
}

/// The objects of the features in the `GeoParquet` file at `path`, each as in its
/// URL on openstreetmap.org, such as `way/120`.
fn objects_given(path: &Path) -> BTreeSet<String> {
    let file = fs::File::open(path).expect("the file is opened");
    ParquetRecordBatchReader::try_new(file, 1024)
        .expect("the file is Parquet")
        .flat_map(|batch| {
            let batch = batch.expect("the rows are read");
            let column = |name| batch.column_by_name(name).expect("the column is there");
            let types = column("osm_type").as_string::<i32>();
            let ids = column("osm_id").as_primitive::<Int64Type>();
            types
                .iter()
                .zip(ids)
                .map(|(osm_type, id)| {
                    let (osm_type, id) = osm_type.zip(id).expect("no value is null");
                    format!("{osm_type}/{id}")
                })
                .collect::<Vec<_>>()
        })
        .collect()
}

/// The shell commands that run tylertoo on its arguments once its input is
/// copied to `copy`.
fn copying_input(copy: &Path) -> String {
    format!(
        "for argument in \"$@\"; do case \"$argument\" in \
         *.parquet) cp \"$argument\" '{}';; esac; done; \"$real\" \"$@\"",
        copy.display()
    )
}

/// The objects the command names as missing from zoom 16, in its order.
fn reported_missing(said: &str) -> Vec<&str> {
    said.lines()
        .filter_map(|line| line.strip_prefix("zoom 16 lacks "))
        .filter(|missing| missing.contains('/'))
        .collect()
}

/// What tylertoo was given and the tiles do not hold is worked out here from
/// both, so that the report is held against what is missing and not against
/// what was missing once. Were nothing missing, the report would go unchecked:
/// the fixture then needs an area that tylertoo drops.
#[test]
fn every_feature_missing_from_zoom_16_is_reported_and_no_other() {
    let path = list("missing.txt", "Example City\nExample North\nExample West\n");
    let given = scratch("missing-given.parquet");
    let output = command(&EXTRACT, &path)
        .env(
            "PATH",
            stub_path_of("tylertoo", "missing", "tiles", &copying_input(&given)),
        )
        .output()
        .expect("the command starts");
    let said = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{said}");
    let held: BTreeSet<String> = written(&path)
        .iter()
        .map(|feature| format!("{}/{}", feature.osm_type, feature.osm_id))
        .collect();
    let given = objects_given(&given);
    let missing: Vec<&String> = given.difference(&held).collect();
    assert!(!missing.is_empty(), "zoom 16 holds all of {given:?}");
    let mut reported = reported_missing(&said);
    reported.sort_unstable();
    assert_eq!(reported, missing, "{said}");
    assert!(missing.contains(&&"way/120".to_owned()), "{missing:?}");
    for kept in ["way/119", "way/121"] {
        assert!(held.contains(kept), "zoom 16 lacks {kept}");
    }
}

/// No feature of Example City is too narrow for the tiles.
#[test]
fn where_zoom_16_lacks_no_feature_the_command_says_so() {
    let output = build(&list("none-missing.txt", "Example City\n"));
    let said = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{said}");
    assert!(said.ends_with("\nzoom 16 lacks 0 of them\n"), "{said}");
    assert!(reported_missing(&said).is_empty(), "{said}");
}

/// tylertoo is made to build Example City's tiles from Example West's features,
/// so that they hold none of Example City's.
#[test]
fn missing_features_are_reported_in_order_and_counted_by_type() {
    let west = list("other-features.txt", "Example West\n");
    let others = scratch("other-features.parquet");
    let output = command(&EXTRACT, &west)
        .env(
            "PATH",
            stub_path_of(
                "tylertoo",
                "other-features",
                "tiles",
                &copying_input(&others),
            ),
        )
        .output()
        .expect("the command starts");
    assert!(output.status.success(), "the build of Example West failed");

    let path = list("all-missing.txt", "Example City\n");
    let given = built("all-missing-given.txt", "Example City\n");
    let of_type = |osm_type: &str| -> Vec<String> {
        let mut ids: Vec<i64> = given
            .iter()
            .filter(|feature| feature.osm_type == osm_type)
            .map(|feature| feature.osm_id)
            .collect();
        ids.sort_unstable();
        ids.iter().map(|id| format!("{osm_type}/{id}")).collect()
    };
    let [nodes, ways, relations] = ["node", "way", "relation"].map(of_type);
    let output = command(&EXTRACT, &path)
        .env(
            "PATH",
            stub_path_of(
                "tylertoo",
                "all-missing",
                "tiles",
                &format!(
                    "for argument in \"$@\"; do case \"$argument\" in \
                     *.parquet) cp '{}' \"$argument\";; esac; done; \"$real\" \"$@\"",
                    others.display()
                ),
            ),
        )
        .output()
        .expect("the command starts");
    let said = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{said}");
    let counts = format!(
        "\nzoom 16 lacks {} of them ({} nodes, {} ways, {} relations)\n",
        given.len(),
        nodes.len(),
        ways.len(),
        relations.len()
    );
    assert!(said.ends_with(&counts), "{said}");
    assert_eq!(
        reported_missing(&said),
        [nodes, ways, relations].concat(),
        "{said}"
    );
}

/// tylertoo is made to stop at zoom 15, which then holds every feature.
#[test]
fn a_feature_held_only_further_out_than_zoom_16_is_reported_missing() {
    let path = list("further-out.txt", "Example City\n");
    let output = command(&EXTRACT, &path)
        .env(
            "PATH",
            stub_path_of(
                "tylertoo",
                "further-out",
                "tiles",
                "for argument in \"$@\"; do shift; \
                 [ \"$argument\" = --max-zoom=16 ] && argument=--max-zoom=15; \
                 set -- \"$@\" \"$argument\"; done; \"$real\" \"$@\"",
            ),
        )
        .output()
        .expect("the command starts");
    let said = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{said}");
    let zooms: BTreeSet<u8> = tiles(&archive(&path)).iter().map(TileCoord::z).collect();
    assert_eq!(zooms, (10..=15).collect(), "the zooms");
    let reported = reported_missing(&said).len();
    assert!(
        said.contains(&format!("\nwrote {reported} features to ")),
        "{said}"
    );
}

/// The build could not tell what such tiles lack. In the first archive the tiles
/// are cut off, and in the second the features do not say their `osm_type`,
/// which tylertoo names their layers by instead.
#[test]
fn tiles_that_cannot_be_read_back_are_refused_and_the_earlier_output_left() {
    for (name, leave, reason) in [
        (
            "cut-off",
            "head -c 1000 \"$argument\" > \"$argument.part\"; mv \"$argument.part\" \"$argument\"",
            "",
        ),
        (
            "no-object",
            "for argument in \"$@\"; do case \"$argument\" in \
             *.parquet) input=\"$argument\";; esac; done; \
             \"$real\" tiles --quiet --force --min-zoom=16 --max-zoom=16 \
             --layer-column=osm_type \"$input\" \"$argument\"",
            "a feature has no osm_type and osm_id of an OSM object",
        ),
    ] {
        let (refused, path) = build_leaving_report(name, leave);
        let said = assert_refused(&refused);
        assert!(
            said.contains(&format!("\nthe tiles cannot be read back: {reason}")),
            "{name}: {said}"
        );
        let after = fs::read(output(&path)).expect("the earlier archive is still there");
        assert_eq!(after, b"an earlier archive", "{name}: the earlier archive");
    }
}

/// An object not uploaded to OSM yet has a negative id, which tylertoo writes as
/// a value of another type than it does the others.
#[test]
fn a_feature_with_a_negative_id_is_found_at_zoom_16() {
    let path = list("negative-id.txt", "Example City\n");
    let feature = r#"{"type":"Feature","geometry":{"type":"Point","coordinates":[0.05,0.05]},"properties":{"@type":"node","@id":-5,"@version":1,"@timestamp":1,"amenity":"bench"}}"#;
    let output = command(&EXTRACT, &path)
        .env(
            "PATH",
            stub_export_path("negative-id", &format!("echo '{feature}'")),
        )
        .output()
        .expect("the command starts");
    let said = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{said}");
    assert!(said.ends_with("\nzoom 16 lacks 0 of them\n"), "{said}");
}

/// A later tylertoo may name its counts otherwise, and the build could then not
/// tell whether to warn.
#[test]
fn a_report_that_lacks_a_count_is_refused_and_the_earlier_output_left() {
    let (refused, path) = build_reported("no-count", r#"{"export":{"merged_features":0}}"#);
    let said = assert_refused(&refused);
    assert!(
        said.contains("tylertoo's report cannot be read: "),
        "{said}"
    );
    assert!(said.contains("valve_dropped_features"), "{said}");
    let after = fs::read(output(&path)).expect("the earlier archive is still there");
    assert_eq!(after, b"an earlier archive", "the earlier archive changed");
}

#[test]
fn a_report_that_is_not_json_or_not_there_is_refused_and_the_earlier_output_left() {
    for (name, leave) in [
        ("no-json", "echo 'no JSON' > \"$report\""),
        ("no-report", "rm \"$report\""),
    ] {
        let (refused, path) = build_leaving_report(name, leave);
        let said = assert_refused(&refused);
        assert!(
            said.contains("tylertoo's report cannot be read: "),
            "{said}"
        );
        let after = fs::read(output(&path)).expect("the earlier archive is still there");
        assert_eq!(after, b"an earlier archive", "the earlier archive changed");
    }
}

/// osmium runs to its end in some calls, and is read as it writes in the final
/// export, where it may be killed in the middle of a line, or of a character.
#[test]
fn where_a_signal_kills_osmium_the_signal_is_named() {
    let export = "--attributes=type,id,version,timestamp";
    for (name, argument, instead) in [
        ("killed-cut", "--strategy=smart", "kill -9 $$"),
        ("killed-export", export, "kill -9 $$"),
        (
            "killed-in-a-line",
            export,
            "printf '{\"type\":'; kill -9 $$",
        ),
        (
            "killed-in-a-character",
            export,
            "printf '\\343'; kill -9 $$",
        ),
    ] {
        let path = list(&format!("{name}.txt"), "Example City\n");
        let killed = command(&EXTRACT, &path)
            .env("PATH", stub_path(name, argument, instead))
            .output()
            .expect("the command starts");
        let said = assert_refused(&killed);
        assert!(said.contains("osmium failed (signal: 9"), "{name}: {said}");
    }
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

/// OSM has nodes, ways, and relations alone.
#[test]
fn an_exported_feature_of_no_type_osm_has_is_refused_by_its_type() {
    let path = list("no-such-type.txt", "Example City\n");
    let feature = r#"{"type":"Feature","geometry":{"type":"Point","coordinates":[0.05,0.05]},"properties":{"@type":"changeset","@id":1,"@version":1,"@timestamp":1,"amenity":"bench"}}"#;
    let output = command(&EXTRACT, &path)
        .env(
            "PATH",
            stub_export_path("no-such-type", &format!("echo '{feature}'")),
        )
        .output()
        .expect("the command starts");
    let said = assert_refused(&output);
    assert!(said.contains("has the type changeset"), "{said}");
}

/// osmium then fails too, since the command stops reading what it writes, which
/// is more than a pipe holds here. The line is the reason all the same.
#[test]
fn a_line_that_is_no_feature_is_the_reason_though_osmium_writes_on() {
    let path = list("writes-on.txt", "Example City\n");
    let output = command(&EXTRACT, &path)
        .env(
            "PATH",
            stub_export_path("writes-on", "yes '{}' | head -n 200000"),
        )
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
