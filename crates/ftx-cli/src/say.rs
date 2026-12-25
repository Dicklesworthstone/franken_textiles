//! Results to stdout, for both binaries.

use std::io::{ErrorKind, Write};

/// Print `text` and a newline to stdout. A reader that has seen enough (`ftx materials list | head`) closes the pipe;
/// that is not a failure, so the rest is dropped and the command keeps its own exit code.
///
/// # Panics
/// When stdout fails in any other way, as `println!` does.
pub(crate) fn say(text: &str) {
    let mut out = std::io::stdout().lock();
    if let Err(e) = writeln!(out, "{text}").and_then(|()| out.flush()) {
        assert!(
            e.kind() == ErrorKind::BrokenPipe,
            "failed printing to stdout: {e}"
        );
    }
}
