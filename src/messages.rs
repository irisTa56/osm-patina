//! What the command tells whoever runs it, on standard error.

use std::fmt::Display;
use std::io::{self, Write};

/// Writes `message` as a line, and carries on where no one reads it any more,
/// such as a pager closed early, which `eprintln!` panics on: the work the
/// message is about is worth finishing all the same.
pub(crate) fn tell(message: impl Display) {
    let _ = writeln!(io::stderr(), "{message}");
}
