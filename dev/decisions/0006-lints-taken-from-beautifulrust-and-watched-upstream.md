# 0006. Take BeautifulRust's lints where they are stricter than the defaults, and watch them upstream rather than follow them

- Status: Proposed
- Date: 2026-12-01

## Context

[BeautifulRust](https://github.com/morganlinton/BeautifulRust) ships the `rust-best-practices` skill, and with it the lints that check what of that skill a machine can check, as `lints/lints.toml` for `Cargo.toml` and `lints/clippy.toml` (both read at `b9718436`, the head of its `main` on 2026-12-01).

- `lints.toml` marks some of its lints as fitting a library and says an application can drop them: `missing_docs`, `missing_panics_doc`, `missing_errors_doc`, `exhaustive_enums`, `print_stdout`, and `print_stderr`.
  - The crate builds a binary and no library, and its `src/main.rs` so far holds a `main` that writes a greeting with `println!`.
  - Two of the six, `missing_panics_doc` and `missing_errors_doc`, are also in clippy's `pedantic` group, so they are on wherever `pedantic` is: a public function that can panic, or that returns a `Result`, is asked to say so in its documentation (`clippy-driver -W help`, clippy 1.100.0, checked 2026-12-02).
- Of the rest, three lines leave a lint weaker than it is without them (clippy 1.100.0, checked 2026-12-02):
  - `all = "warn"` lowers clippy's `correctness` lints from `deny`, their default, to `warn`: a comparison of a `u8` with `< 0` failed clippy under the defaults and passed it with a warning under that line.
  - `module_inception = "allow"` turns off a lint that is `warn` by default.
  - `must_use_candidate` and `enum_glob_use` at `allow` turn off two members of `pedantic`, which the file sets to `warn`. The first flags a `pub` function, not a `pub(crate)` one, that returns a value and could be marked `#[must_use]`; the second flags `use Enum::*` wherever it is written, for which clippy suggests naming the variants (`cargo clippy --explain` and a run on a binary crate).
- Several of its lines leave a lint at the level it has without them (`clippy-driver -W help` and runs of clippy, 1.100.0, checked 2026-12-02):
  - `unsafe_op_in_unsafe_fn = "warn"`, which the 2024 edition this crate is on already warns on;
  - `expect_used` and `module_name_repetitions` at `allow`, both in clippy's `restriction` group, which is off by default;
  - `fn_params_excessive_bools`, `struct_excessive_bools`, `wildcard_imports`, `cast_possible_truncation`, and `cast_sign_loss` at `warn`, all in `pedantic`, which the file also sets to `warn`;
  - and in `clippy.toml`, `allow-expect-in-tests`, which loosens `expect_used`, a lint `lints.toml` itself sets to `allow`, and `allow-print-in-tests`, which loosens `print_stdout` and `print_stderr`, two of the library lints.
- Under the lints that stay, with the settings of `clippy.toml` that stay, that code draws no warning (`cargo clippy --all-targets`, run 2026-12-02).
- `qa:rust:clippy` runs clippy with `-D warnings` and is part of the gate every commit passes ([`mise.toml`](../../mise.toml)), so any lint added to the set fails commits until the code meets it.
- Cargo's `[lints]` table takes entries from elsewhere only from a workspace root's `[workspace.lints]`, not from a file such as `lints.toml` or from a URL ([the manifest's `lints` section](https://doc.rust-lang.org/cargo/reference/manifest.html#the-lints-section) and [the workspace's](https://doc.rust-lang.org/cargo/reference/workspaces.html#the-lints-table)).
- dotfiles' `upstream:pin-check`, which this repository's CI already runs, says when a path pinned in an upstream repository differs between the pinned commit and the upstream's default branch, and opens a pull request moving the pin ([its documentation](https://github.com/irisTa56/dotfiles/blob/main/tasks/README.md#upstreampin-check)).

## Decision

The lints are taken from the upstream files by these rules:

- `Cargo.toml` writes none of the lints `lints/lints.toml` marks as fitting a library, which leaves four of them off and `missing_panics_doc` and `missing_errors_doc` on through `pedantic`.
- It sets each other lint of that file at the stricter of its level there and the level the lint has without that line, which is its default or the level a group `Cargo.toml` sets, such as `pedantic`, gives it.
- It writes no line that leaves a lint at the level it has without that line.
- `clippy.toml` takes the settings of `lints/clippy.toml` that act on a lint `Cargo.toml` turns on.

A marker beside each pins its upstream file at the commit it was taken from, so `upstream:pin-check` reports a change to either file, and not to the rest of `lints/`, and the pull request it opens is where the change is taken into this repository's files by hand, by the same rules, with the code changed to meet it.
`Cargo.toml` adds one lint of its own, which the pin does not watch: cargo's `unused_dependencies`, at `deny`, since `-D warnings` in `qa:rust:clippy` reaches rustc's and clippy's lints and leaves a lint of cargo's a warning that passes; at `deny` it fails every cargo build, not the gate alone, so a crate is added in the commit that first uses it (a run of cargo 1.100.0, 2026-12-02).

## Rejected alternatives

- **Turning on the other four library lints too**: upstream marks them as fitting a library; here `print_stdout` would flag how `main` writes its output, `missing_docs` would ask for documentation of the crate itself, and `exhaustive_enums` and `print_stderr` flag nothing (`cargo clippy --all-targets` with the six added, run 2026-12-02).
- **Taking upstream's levels as they are**: the copy would differ from the upstream file only in the library lints, which makes a change there simpler to carry over, but `correctness` would warn rather than fail wherever `-D warnings` is not given, such as a plain `cargo clippy` or an editor, and `module_inception`, `must_use_candidate`, and `enum_glob_use` would not be checked at all, even under the gate; upstream turns the last two off as noise or as an idiom it accepts, but here the first can flag only a `pub` function, which `unreachable_pub` keeps to items reachable from the crate root, and the second asks for variants named rather than globbed.
- **Writing every upstream line that does not weaken a lint, those that change nothing included**: the copy would sit closer to the upstream file, but a reader could no longer tell from the list which lines change a lint's level and which change nothing, where a preference for lint settings that each change something wants every line to count.
- **Following the upstream files as they change**: Cargo cannot take the lints from the upstream file, and a copy refreshed by a job would turn each lint added upstream into failed commits until the code meets it, while the pull request `upstream:pin-check` opens leaves the timing to the maintainer.
- **A job that opens a pull request with the upstream change applied to this repository's files**: it leaves the timing to the maintainer as well, but `Cargo.toml` holds the package besides the lints and differs from the upstream file in which lints it writes and at what level, so the job would have to carry that rule, and the code would still be changed by hand to meet a new lint before the pull request could merge.
- **Only clippy's `pedantic` group**: it needs no pin and no bump to take in, but it leaves out the lints that `lints.toml` sets outside clippy's `pedantic` and default groups, such as those on panics, on suppressions, on `unsafe` blocks, and on `as` conversions (`clippy-driver -W help`, clippy 1.100.0, checked 2026-12-01), so a review would have to check those by reading, on the judgment, not checked against any source, that a rule checked by a machine is broken less than one checked by a reader.

## Consequences

- **Dependencies added**: none to the build; the lint set follows BeautifulRust's choices where they are stricter than the defaults, and the pin makes `upstream:pin-check` fetch that repository.
- **Risks**:
  - A rule this repository disagrees with may arrive upstream; the bump pull request shows it, and the local copy may leave it out, which the pin does not prevent, since it compares the upstream with itself.
  - Taking a change from upstream means judging each line against the defaults of the clippy then installed, not copying it; a default that changes later is not reported by `upstream:pin-check`.
  - A clippy update can fail the gate as well, since clippy's default groups and `pedantic` grow with it and the toolchain is not pinned (`mise.toml` installs the latest Rust); `upstream:pin-check` does not announce it.
  - `clippy.toml` sets `max-fn-params-bools = 0`, so a function or a trait method that the crate declares with a `bool` parameter fails the gate, including one in a test, though a method implementing a trait does not (a run of clippy 1.100.0, 2026-12-01).
