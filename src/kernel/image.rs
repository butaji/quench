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

/// The first of the programs EXTS that EXE holds, and which one it is.
pub fn program(exe: &str, exts: &[&str]) -> Result<Option<(usize, Span)>, String> {
    let mut whole = Span::whole(exe)?;
    let before = |end: usize, n: usize| (whole.len as usize).checked_sub(end + n).and_then(|at| whole.read(at, n).ok());
    let Some(tail) = before(0, TAIL).filter(|t| t.ends_with(MAGIC)) else { return Ok(None) };
    let index = tail.first_chunk().and_then(|&n| before(TAIL, usize::from_le_bytes(n))).ok_or("image: invalid archive length")?;
    let index = std::str::from_utf8(&index).map_err(|_| "image: a bad index")?;
    let place = |ext: &str| index.lines().filter_map(|l| l.split_once('\t')).find(|(names, _)| names.split(' ').any(|w| w == ext)).and_then(|(_, at)| at.split_once('\t'));
    let Some((which, (at, len))) = exts.iter().enumerate().find_map(|(i, ext)| place(ext).map(|p| (i, p))) else { return Ok(None) };
    (whole.at, whole.len) = (at.parse().map_err(|_| "image: a bad place")?, len.parse().map_err(|_| "image: a bad length")?);
    Ok(Some((which, whole)))
}
