use std::fs::File;
use std::os::fd::AsRawFd;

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
    pub fn read(&self, at: usize, b: &mut [u8]) -> bool {
        unsafe { libc::pread(self.file.as_raw_fd(), b.as_mut_ptr().cast(), b.len(), (self.at + at as u64) as libc::off_t) == b.len() as isize }
    }
}

/// The first program EXE holds that is for every file (named *) or for files that end with EXT, and whether it is for every file.
pub fn program(exe: &str, ext: &str) -> Result<Option<(Span, bool)>, String> {
    let mut whole = Span::whole(exe)?;
    let before = |end: usize, b: &mut [u8]| (whole.len as usize).checked_sub(end + b.len()).is_some_and(|at| whole.read(at, b));
    let mut tail = [[0; 8]; TAIL / 8];
    if !before(0, tail.as_flattened_mut()) || tail[1] != MAGIC { return Ok(None) }
    let mut index = vec![0; usize::from_le_bytes(tail[0]).min(whole.len as usize)];
    if !before(TAIL, &mut index) { return Err("image: invalid archive length".into()) }
    for line in index.split(|&c| c == b'\n') {
        let mut parts = line.split(|&c| c == b'\t');
        let Some(name) = parts.next().and_then(|names| names.split(|&c| c == b' ').find(|&w| w == b"*" || !w.is_empty() && w == ext.as_bytes())) else { continue };
        let mut number = |what: &str| parts.next().and_then(|n| std::str::from_utf8(n).ok()?.parse().ok()).ok_or_else(|| format!("image: a bad {what}"));
        (whole.at, whole.len) = (number("place")?, number("length")?);
        return Ok(Some((whole, name == b"*")));
    }
    Ok(None)
}
