# 0006. Take BeautifulRust's lints for an application, and watch them upstream rather than follow them

- Status: Proposed
- Date: 2026-12-01

## Context

[BeautifulRust](https://github.com/morganlinton/BeautifulRust) ships the `rust-best-practices` skill, and with it the lints that check what of that skill a machine can check, as `lints/lints.toml` for `Cargo.toml` and `lints/clippy.toml` (both read at `b9718436`, the head of its `main` on 2026-12-01).

- `lints.toml` marks some of its lints as fitting a library and says an application can drop them: `missing_docs`, `missing_panics_doc`, `missing_errors_doc`, `exhaustive_enums`, `print_stdout`, and `print_stderr`.
  - The crate builds a binary and no library, and its `src/main.rs` so far holds a `main` that writes a greeting with `println!`.
- Under the rest, with `clippy.toml` as it stands, that code draws no warning (`cargo clippy --all-targets`, run 2026-12-01).
- `qa:rust:clippy` runs clippy with `-D warnings` and is part of the gate every commit passes ([`mise.toml`](../../mise.toml)), so any lint added to the set fails commits until the code meets it.
- Cargo's `[lints]` table takes entries from elsewhere only from a workspace root's `[workspace.lints]`, not from a file such as `lints.toml` or from a URL ([the manifest's `lints` section](https://doc.rust-lang.org/cargo/reference/manifest.html#the-lints-section) and [the workspace's](https://doc.rust-lang.org/cargo/reference/workspaces.html#the-lints-table)).
- dotfiles' `upstream:pin-check`, which this repository's CI already runs, says when a path pinned in an upstream repository differs between the pinned commit and the upstream's default branch, and opens a pull request moving the pin ([its documentation](https://github.com/irisTa56/dotfiles/blob/main/tasks/README.md#upstreampin-check)).

## Decision

`Cargo.toml` sets the lints of `lints/lints.toml` less the six it marks as fitting a library, and `clippy.toml` takes the settings of `lints/clippy.toml` whole.
A marker beside each pins its upstream file at the commit it was taken from, so `upstream:pin-check` reports a change to either file, and not to the rest of `lints/`, and the pull request it opens is where the change is taken into this repository's files by hand, with the code changed to meet it.
`Cargo.toml` adds one lint of its own, which the pin does not watch: cargo's `unused_dependencies`, at `deny`, since `-D warnings` in `qa:rust:clippy` reaches rustc's and clippy's lints and leaves a lint of cargo's a warning that passes.

## Rejected alternatives

- **Taking the library lints too**: upstream marks them as fitting a library; here `print_stdout` would flag how `main` writes its output, `missing_docs` would ask for documentation of the crate itself, and the other four flag nothing (`cargo clippy --all-targets` with the six added, run 2026-12-01).
- **Following the upstream files as they change**: Cargo cannot take the lints from the upstream file, and a copy refreshed by a job would turn each lint added upstream into failed commits until the code meets it, while the pull request `upstream:pin-check` opens leaves the timing to the maintainer.
- **A job that opens a pull request with the upstream change applied to this repository's files**: it leaves the timing to the maintainer as well, but `Cargo.toml` holds the package besides the lints and leaves six of the upstream lints out, so the job would have to carry the list of what is left out and where the lints sit, and the code would still be changed by hand to meet a new lint before the pull request could merge.
- **Only clippy's `pedantic` group**: it needs no pin and no bump to take in, but it leaves out the lints that `lints.toml` sets outside clippy's `pedantic` and default groups, such as those on panics, on suppressions, on `unsafe` blocks, and on `as` conversions (`clippy-driver -W help`, clippy 1.100.0, checked 2026-12-01), so a review would have to check those by reading, on the judgment, not checked against any source, that a rule checked by a machine is broken less than one checked by a reader.

## Consequences

- **Dependencies added**: none to the build; the lint set follows BeautifulRust's choices, and the pin makes `upstream:pin-check` fetch that repository.
- **Risks**:
  - A rule this repository disagrees with may arrive upstream; the bump pull request shows it, and the local copy may leave it out, which the pin does not prevent, since it compares the upstream with itself.
  - A clippy update can fail the gate as well, since the `all` and `pedantic` groups grow with it and the toolchain is not pinned (`mise.toml` installs the latest Rust); `upstream:pin-check` does not announce it.
  - `clippy.toml` sets `max-fn-params-bools = 0`, so a function or a trait method that the crate declares with a `bool` parameter fails the gate, including one in a test, though a method implementing a trait does not (a run of clippy 1.100.0, 2026-12-01).
