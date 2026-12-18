//! The residual cache: the residual of a program specialized against the cached library, kept as
//! QuenchCode text. The key text is the library digest, the printed program term and its pending
//! installs. It names the file by a hash and is stored ahead of the residual, so a load compares
//! it byte for byte and a file of another key (a hash collision) is a miss. Arguments are a run
//! input, so they are not part of the key.

use std::path::PathBuf;

use super::library::{cache_file, digest, fnv, write_atomically, FNV_OFFSET};
use crate::kernel::Machine;
use crate::read;
use crate::term::T;

/// The extension of a residual file, after the library's name stem.
const RESIDUAL_EXT: &str = "residual.qc";
const HEADER_END: u8 = b'\n';

/// A residual's key: its text, and the file that holds it when the cache is on.
pub struct Key {
    text: String,
    file: PathBuf,
}

/// The key of the residual of `term` with `installs`, or `None` when the cache is off.
pub fn key(m: &Machine, term: T, installs: T) -> Option<Key> {
    let text = format!("{:016x}\n{}\n{}", digest(), read::print(&m.store, term), read::print(&m.store, installs));
    let file = cache_file(fnv(FNV_OFFSET, text.as_bytes()), RESIDUAL_EXT)?;
    Some(Key { text, file })
}

/// The residual stored under `key`, read into `m`, if the file holds that key.
pub fn load(m: &mut Machine, key: &Key) -> Option<T> {
    let bytes = std::fs::read(&key.file).ok()?;
    let (stored, residual) = split_header(&bytes)?;
    if stored != key.text.as_bytes() {
        return None;
    }
    read::read(&mut m.store, std::str::from_utf8(residual).ok()?).ok()
}

/// Stores `residual` under `key` when its text reads back unchanged; a residual that does not is
/// left uncached, so a hit is always the residual the partial evaluator made.
pub fn store(m: &mut Machine, key: &Key, residual: T) -> Option<()> {
    let text = read::print(&m.store, residual);
    let back = read::read(&mut m.store, &text).ok()?;
    if read::print(&m.store, back) != text {
        return None;
    }
    let file = format!("{}\n{}{}", key.text.len(), key.text, text);
    write_atomically(&key.file, file.as_bytes()).ok()
}

/// The key bytes and the residual bytes of a file: its header is the key's length and a newline.
fn split_header(bytes: &[u8]) -> Option<(&[u8], &[u8])> {
    let end = bytes.iter().position(|&b| b == HEADER_END)?;
    let len: usize = std::str::from_utf8(&bytes[..end]).ok()?.parse().ok()?;
    let body = &bytes[end + 1..];
    (len <= body.len()).then(|| body.split_at(len))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn temp(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("quench-residual-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("scratch directory");
        dir.join("residual.qc")
    }

    fn key_at(file: &Path, text: &str) -> Key {
        Key { text: text.to_owned(), file: file.to_path_buf() }
    }

    #[test]
    fn a_stored_residual_loads_under_its_key_only() {
        let file = temp("key");
        let mut m = crate::dsl::boot().expect("the DSL boots");
        let residual = read::read(&mut m.store, "(do (define f (fn (x) (+ x 1))) (f 2))").expect("reads");
        let good = key_at(&file, "digest\nprogram\ninstalls");
        assert!(store(&mut m, &good, residual).is_some());
        let loaded = load(&mut m, &good).expect("the residual loads under its key");
        assert_eq!(read::print(&m.store, loaded), read::print(&m.store, residual));
        let collided = key_at(&file, "digest\nanother program\ninstalls");
        assert!(load(&mut m, &collided).is_none(), "a file of another key is a miss");
    }

    #[test]
    fn a_header_that_does_not_parse_is_a_miss() {
        assert!(split_header(b"not a header").is_none());
        assert!(split_header(b"99\nshort").is_none());
        assert_eq!(split_header(b"3\nabcdef"), Some((&b"abc"[..], &b"def"[..])));
    }
}
