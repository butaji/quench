//! Dev sessions read the QuenchCode compiler's seed from disk. A seed that differs from the one
//! compiled in is compiled at run time (as bytecode) instead, so an edit to it takes effect
//! without rustc. A binary that never calls `adopt` keeps the built-in seed.

use std::path::Path;
use std::sync::OnceLock;

use super::boot;

/// The seed on disk, when it differs from the one compiled in.
static SEED: OnceLock<String> = OnceLock::new();

/// The seed the QuenchCode compiler is compiled from: the one on disk, once adopted.
pub fn seed() -> &'static str {
    SEED.get().map_or(boot::SEED, String::as_str)
}

/// Reads the seed under `root` and adopts it when it differs from the one compiled in.
pub fn adopt(root: &Path) -> Result<(), String> {
    let seed = std::fs::read_to_string(root.join(boot::SEED_PATH)).map_err(|e| format!("{}: {e}", boot::SEED_PATH))?;
    if seed != boot::SEED {
        _ = SEED.set(seed);
    }
    Ok(())
}
