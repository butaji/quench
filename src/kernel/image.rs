//! The quench binary's image: the seed executable with the prebuilt KQ programs appended, one per file
//! extension. Layout after the seed: for each program, its extension, a NUL, its byte count (u64 LE)
//! and its text; then the byte count of all that (u64 LE) and `MAGIC`. `qx build` packs it
//! (`%sys-pack`); the seed reads its own trailer (`program`).

use std::io::{Read, Seek, SeekFrom};

const MAGIC: &[u8; 8] = b"QNCHIMG1";
const WORD: usize = 8;

/// Writes `seed`'s bytes, then the programs, to `out`, executable.
pub fn pack(out: &str, seed: &str, programs: &[(String, String)]) -> Result<(), String> {
    let mut bytes = std::fs::read(seed).map_err(|e| format!("{seed}: {e}"))?;
    let start = bytes.len();
    for (ext, text) in programs {
        bytes.extend_from_slice(ext.as_bytes());
        bytes.push(0);
        bytes.extend_from_slice(&(text.len() as u64).to_le_bytes());
        bytes.extend_from_slice(text.as_bytes());
    }
    let body = (bytes.len() - start) as u64;
    bytes.extend_from_slice(&body.to_le_bytes());
    bytes.extend_from_slice(MAGIC);
    let tmp = format!("{out}.tmp-{}", std::process::id());
    std::fs::write(&tmp, &bytes).map_err(|e| format!("{tmp}: {e}"))?;
    std::fs::set_permissions(&tmp, <std::fs::Permissions as std::os::unix::fs::PermissionsExt>::from_mode(0o755)).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, out).map_err(|e| format!("{out}: {e}"))
}

/// The program for files ending in `.EXT` in the executable `exe`'s image, or None.
pub fn program(exe: &str, ext: &str) -> Result<Option<String>, String> {
    let mut f = std::fs::File::open(exe).map_err(|e| format!("{exe}: {e}"))?;
    let mut tail = [0u8; 2 * WORD];
    if f.seek(SeekFrom::End(-(2 * WORD as i64))).is_err() || f.read_exact(&mut tail).is_err() || &tail[WORD..] != MAGIC {
        return Ok(None);
    }
    let body = u64::from_le_bytes(tail[..WORD].try_into().expect("a word")) as i64;
    f.seek(SeekFrom::End(-(2 * WORD as i64) - body)).map_err(|e| e.to_string())?;
    let mut b = vec![0; body as usize];
    f.read_exact(&mut b).map_err(|e| e.to_string())?;
    let mut i = 0;
    while i < b.len() {
        let nul = b[i..].iter().position(|&c| c == 0).ok_or("image: no extension end")? + i;
        let n = u64::from_le_bytes(b[nul + 1..nul + 1 + WORD].try_into().map_err(|_| "image: short length")?) as usize;
        let text = nul + 1 + WORD;
        if &b[i..nul] == ext.as_bytes() {
            return Ok(Some(String::from_utf8_lossy(&b[text..text + n]).into_owned()));
        }
        i = text + n;
    }
    Ok(None)
}
