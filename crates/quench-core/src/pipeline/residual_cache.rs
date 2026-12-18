//! The residual cache: the residual of a program specialized against the cached library, kept as
//! QuenchCode text. The key is the library digest (the format, the crate, the executable and the
//! DSL sources) with the printed program term and its pending installs, so a run with the same
//! program skips the partial evaluator and reads the residual back. Arguments are a run input, so
//! they are not part of the key.

use std::path::{Path, PathBuf};

use super::library::{cache_file, digest, fnv, write_atomically, FNV_OFFSET};
use crate::kernel::Machine;
use crate::read;
use crate::term::T;

/// The extension of a residual file, after the library's name stem.
const RESIDUAL_EXT: &str = "residual.qc";

/// The file the residual of `term` with `installs` is cached in, or `None` when the cache is off.
pub fn path(m: &Machine, term: T, installs: T) -> Option<PathBuf> {
    let program = format!("{}\n{}", read::print(&m.store, term), read::print(&m.store, installs));
    cache_file(fnv(fnv(FNV_OFFSET, &digest().to_le_bytes()), program.as_bytes()), RESIDUAL_EXT)
}

/// The residual at `path`, read into `m`, if it is there.
pub fn load(m: &mut Machine, path: &Path) -> Option<T> {
    let text = std::fs::read_to_string(path).ok()?;
    read::read(&mut m.store, &text).ok()
}

/// Stores `residual` at `path` when its text reads back unchanged; a residual that does not is
/// left uncached, so a hit is always the residual the partial evaluator made.
pub fn store(m: &mut Machine, path: &Path, residual: T) -> Option<()> {
    let text = read::print(&m.store, residual);
    let back = read::read(&mut m.store, &text).ok()?;
    if read::print(&m.store, back) != text {
        return None;
    }
    write_atomically(path, text.as_bytes()).ok()
}
