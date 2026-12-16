//! Idempotent build-script output writes that keep `OUT_DIR` timestamps intact when bytes match.

use std::{fs, io, path::Path};

/// Writes `contents` to `path` only when the file is missing or its bytes differ, so Cargo avoids
/// invalidating downstream rebuilds on unchanged generated outputs.
pub fn write_if_changed(path: &Path, contents: impl AsRef<[u8]>) -> io::Result<()> {
    let bytes = contents.as_ref();
    if matches!(fs::read(path), Ok(existing) if existing == bytes) {
        return Ok(());
    }
    fs::write(path, bytes)
}
