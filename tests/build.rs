//! Runs the command that builds the archive, as a developer would.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::LazyLock;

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

/// `osm-patina build` on the extract at `extract` and the list at `list`.
fn command(extract: &Path, list: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_osm-patina"));
    command
        .arg("build")
        .arg("--extract")
        .arg(extract)
        .arg("--municipalities")
        .arg(list);
    command
}

/// Runs `osm-patina build` on the fixture's extract and the list at `list`.
fn build(list: &Path) -> Output {
    command(&EXTRACT, list)
        .output()
        .expect("the command starts")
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

/// Until the command can build, it says so rather than end as if it had.
#[test]
fn a_list_that_names_a_municipality_is_not_built_yet() {
    let said = assert_refused(&build(&list("one.txt", "Example City\nrelation/1\n")));
    assert!(said.contains("cannot build an archive yet"), "{said}");
}
