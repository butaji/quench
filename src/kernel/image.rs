use std::fs::File;
use std::os::fd::AsRawFd;

const MAGIC: &[u8; 8] = b"QNCHIMG2";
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

    /// N bytes of the span from AT on.
    pub fn read(&self, at: usize, n: usize) -> std::io::Result<Vec<u8>> {
        let (mut b, from) = (Vec::<u8>::with_capacity(n), (self.at + at as u64) as libc::off_t);
        if unsafe { libc::pread(self.file.as_raw_fd(), b.as_mut_ptr().cast(), n, from) } != n as isize { return Err(std::io::ErrorKind::UnexpectedEof.into()) }
        unsafe { b.set_len(n) };
        Ok(b)
    }
}

/// The entry of the first of the names WANTED that the archive at the end of WHOLE holds, and which name it was: a program for files that end so, or the "data" archive of files by path.
pub fn program(mut whole: Span, wanted: &[&str]) -> Result<Option<(usize, Span)>, String> {
    let before = |end: usize, n: usize| (whole.len as usize).checked_sub(end + n).and_then(|at| whole.read(at, n).ok());
    let Some(tail) = before(0, TAIL).filter(|t| t.ends_with(MAGIC)) else { return Ok(None) };
    let index = tail.first_chunk().and_then(|&n| before(TAIL, usize::from_le_bytes(n))).ok_or("image: invalid archive length")?;
    for (i, name) in wanted.iter().enumerate() {
        let Some(line) = index.split(|&b| b == b'\n').find(|l| l.split(|&b| b == b'\t').next().is_some_and(|names| names.split(|&b| b == b' ').any(|w| w == name.as_bytes()))) else { continue };
        let mut places = line.split(|&b| b == b'\t').skip(1).map(|n| std::str::from_utf8(n).ok()?.parse::<u64>().ok());
        let (Some(Some(at)), Some(Some(len))) = (places.next(), places.next()) else { return Err("image: a bad place".into()) };
        (whole.at, whole.len) = (whole.at + at, len);
        return Ok(Some((i, whole)));
    }
    Ok(None)
}
