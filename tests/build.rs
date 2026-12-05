//! Runs the command that builds the archive, as a developer would.

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};

/// Runs `osm-patina build` with the arguments given after it.
fn build(arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_osm-patina"))
        .arg("build")
        .args(arguments)
        .output()
        .expect("the command starts")
}

/// Writes a municipality list for the test that names it, and returns its path.
fn list(name: &str, contents: &str) -> PathBuf {
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    fs::write(&path, contents).expect("the list is written");
    path
}

fn assert_refused(output: &Output) -> String {
    assert!(!output.status.success(), "it exited as if it had built");
    String::from_utf8_lossy(&output.stderr).into_owned()
}

#[test]
fn an_empty_list_is_refused() {
    let path = list("empty.txt", "");
    let said = assert_refused(&build(&["--municipalities", path.to_str().unwrap()]));
    assert!(said.contains("lists no municipality"), "{said}");
}

#[test]
fn a_list_of_comments_and_blank_lines_is_refused() {
    let path = list(
        "comments-only.txt",
        "# Example City\n\n   \n  # relation/1\n",
    );
    let said = assert_refused(&build(&["--municipalities", path.to_str().unwrap()]));
    assert!(said.contains("lists no municipality"), "{said}");
}

#[test]
fn a_list_of_comments_after_a_byte_order_mark_is_refused() {
    let path = list("bom-comments-only.txt", "\u{feff}# my list\n");
    let said = assert_refused(&build(&["--municipalities", path.to_str().unwrap()]));
    assert!(said.contains("lists no municipality"), "{said}");
}

#[test]
fn a_list_that_cannot_be_read_is_refused_by_its_path() {
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("no-such-list.txt");
    let said = assert_refused(&build(&["--municipalities", path.to_str().unwrap()]));
    assert!(said.contains("no-such-list.txt cannot be read"), "{said}");
}

/// Until the command can build, it says so rather than end as if it had.
#[test]
fn a_list_that_names_a_municipality_is_not_built_yet() {
    let path = list("one.txt", "Example City\n");
    let said = assert_refused(&build(&["--municipalities", path.to_str().unwrap()]));
    assert!(said.contains("cannot build an archive yet"), "{said}");
}
