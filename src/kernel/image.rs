use std::fs::File;
use std::os::unix::fs::FileExt;

const MAGIC: [u8; 8] = super::mem::layout("PACK-MAGIC").to_le_bytes();
/// The length of the index and the magic end the file.
const TAIL: usize = 16;

/// A run of bytes in a file that starts on a page boundary: a whole native image, or a program inside a quench binary.
pub struct Span {
    pub file: File,
    pub at: u64,
    pub len: u64,
}

impl Span {
    pub fn whole(path: &str) -> Result<Span, String> {
        let file = File::open(path).map_err(|e| format!("{path}: {e}"))?;
        let len = file.metadata().map_err(|e| e.to_string())?.len();
        Ok(Span { file, at: 0, len })
    }

    /// Fills B with the bytes of the span from AT on.
    pub fn read(&self, at: usize, b: &mut [u8]) -> std::io::Result<()> { self.file.read_exact_at(b, self.at + at as u64) }
}

/// The first program EXE holds that is for every file (named *) or for files that end with EXT, and whether it is for every file.
pub fn program(exe: &str, ext: &str) -> Result<Option<(Span, bool)>, String> {
    let mut whole = Span::whole(exe)?;
    let before = |end: usize, n: usize| (whole.len as usize).checked_sub(end + n).and_then(|at| { let mut b = vec![0; n]; whole.read(at, &mut b).ok().map(|()| b) });
    let Some(tail) = before(0, TAIL).filter(|t| t.ends_with(&MAGIC)) else { return Ok(None) };
    let index = tail.first_chunk().and_then(|&n| before(TAIL, usize::from_le_bytes(n))).ok_or("image: invalid archive length")?;
    for line in index.split(|&c| c == b'\n') {
        let mut parts = line.split(|&c| c == b'\t');
        let Some(name) = parts.next().and_then(|names| names.split(|&c| c == b' ').find(|&w| w == b"*" || !w.is_empty() && w == ext.as_bytes())) else { continue };
        let mut number = |what: &str| parts.next().and_then(|n| std::str::from_utf8(n).ok()?.parse().ok()).ok_or_else(|| format!("image: a bad {what}"));
        (whole.at, whole.len) = (number("place")?, number("length")?);
        return Ok(Some((whole, name == b"*")));
    }
    Ok(None)
}
