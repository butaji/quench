//! Dev sessions read the QuenchCode compiler's seed and the standard library's sources from disk.
//! A seed that differs from the one compiled in is compiled at run time (as bytecode) instead, and
//! so is a library that differs from the native one, so an edit to either takes effect without
//! rustc. A binary that never calls `adopt` keeps the built-in seed and library.

use std::sync::OnceLock;

use super::{algebra, boot, native};

/// The seed and the library's text on disk, each when it differs from the one compiled in.
static SEED: OnceLock<String> = OnceLock::new();
static STDLIB: OnceLock<Vec<(String, String)>> = OnceLock::new();

/// The seed the QuenchCode compiler is compiled from: the one on disk, once adopted.
pub fn seed() -> &'static str {
    SEED.get().map_or(boot::SEED, String::as_str)
}

/// The library's files on disk (each path and text, in load order), once adopted; none when the
/// native library is theirs.
pub fn stdlib() -> Option<&'static [(String, String)]> {
    STDLIB.get().map(Vec::as_slice)
}

/// `text`, kept in `cell` when it differs from `built`.
fn keep(cell: &OnceLock<String>, text: String, built: &str) {
    if text != built {
        _ = cell.set(text);
    }
}

/// Reads the seed and the library on disk and adopts each that differs from the one compiled in.
pub fn adopt() -> Result<(), String> {
    keep(&SEED, algebra::source(boot::SEED_PATH)?, boot::SEED);
    let files = native::stdlib::SOURCES.iter().map(|(p, _)| Ok((p.to_string(), algebra::source(p)?))).collect::<Result<Vec<_>, String>>()?;
    if files.iter().zip(native::stdlib::SOURCES).any(|((_, text), (_, built))| text != built) {
        _ = STDLIB.set(files);
    }
    Ok(())
}
