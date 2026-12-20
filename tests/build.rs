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

/// Runs `osm-patina build` on the fixture's extract and the list at `list`.
fn build(list: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_osm-patina"))
        .arg("build")
        .arg("--extract")
        .arg(&*EXTRACT)
        .arg("--municipalities")
        .arg(list)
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
    assert!(said.contains("these ids: relation/2"), "{said}");
}

/// Until the command can build, it says so rather than end as if it had.
#[test]
fn a_list_that_names_a_municipality_is_not_built_yet() {
    let said = assert_refused(&build(&list("one.txt", "Example City\nrelation/1\n")));
    assert!(said.contains("cannot build an archive yet"), "{said}");
}
