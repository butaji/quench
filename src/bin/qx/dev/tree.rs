//! The QuenchCode tree as the builder reads it. `qx gen` makes its generated code from the sources
//! on disk through `read` (a `Reader`, passed to the library's generators). The runtime reads the
//! same tree on demand, so editing QuenchCode never rebuilds Rust.

use super::session::root;

/// A source of the tree as it is on disk now, checked pure (`purity::check`): the builder's reader.
pub fn read(path: &str) -> Result<String, String> {
    let text = text(path)?;
    ql::qc::purity::check(path, &text)?;
    Ok(text)
}

/// The text of a file under the crate root, unchecked.
pub fn text(path: &str) -> Result<String, String> {
    std::fs::read_to_string(root().join(path)).map_err(|e| format!("{path}: {e}"))
}
