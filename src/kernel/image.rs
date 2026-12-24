use std::fs::File;
use std::os::fd::AsRawFd;

const MAGIC: [u8; 8] = super::mem::layout("PACK-MAGIC").to_le_bytes();
/// The length of the index and the magic end the file.
const TAIL: usize = 16;

/// The runtime expects a P1 program in a standalone archive, P2 in a language bundle.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Projection { Program = 1, Compiler = 2 }

/// A run of bytes in a file that starts on a page boundary: a whole native image, or a program inside a quench binary.
pub struct Span {
    pub file: File,
    pub at: u64,
    pub len: u64,
    pub following: Projection,
}

impl Span {
    pub fn whole(path: &str) -> Result<Span, String> {
        let file = File::open(path).map_err(|e| format!("{path}: {e}"))?;
        let len = file.metadata().map_err(|e| e.to_string())?.len();
        Ok(Span { file, at: 0, len, following: Projection::Compiler })
    }

    /// N bytes of the span from AT on.
    pub fn read(&self, at: usize, n: usize) -> std::io::Result<Vec<u8>> {
        let mut b = Vec::<u8>::with_capacity(n);
        self.read_to(at, b.as_mut_ptr(), n)?;
        unsafe { b.set_len(n) };
        Ok(b)
    }

    /// Its first N words.
    pub fn words<const N: usize>(&self) -> std::io::Result<[u64; N]> {
        let mut b = [0u64; N];
        self.read_to(0, b.as_mut_ptr().cast(), N * 8)?;
        Ok(b.map(u64::from_le))
    }

    fn read_to(&self, at: usize, to: *mut u8, n: usize) -> std::io::Result<()> {
        let got = unsafe { libc::pread(self.file.as_raw_fd(), to.cast(), n, (self.at + at as u64) as libc::off_t) };
        if got == n as isize { Ok(()) } else { Err(std::io::ErrorKind::UnexpectedEof.into()) }
    }
}

/// The first program EXE holds that is for every file (named *, or ** when it takes its arguments as they are) or for files that end with EXT.
/// Pick the expected projection from the archive entry, independently of the linked image header.
/// With it, whether the entry is **.
pub fn program(exe: &str, ext: &str) -> Result<Option<(Span, bool)>, String> {
    Ok(entry(Span::whole(exe)?, |w| w.starts_with(b"*") || !w.is_empty() && w == ext.as_bytes())?.map(|(mut span, stars)| {
        if stars == 1 { span.following = Projection::Program }
        (span, stars == 2)
    }))
}

/// The first entry of the archive at the end of WHOLE with a name IS takes, and how many stars that name is.
pub fn entry(mut whole: Span, is: impl Fn(&[u8]) -> bool) -> Result<Option<(Span, usize)>, String> {
    let before = |end: usize, n: usize| (whole.len as usize).checked_sub(end + n).and_then(|at| whole.read(at, n).ok());
    let Some(tail) = before(0, TAIL).filter(|t| t.ends_with(&MAGIC)) else { return Ok(None) };
    let index = tail.first_chunk().and_then(|&n| before(TAIL, usize::from_le_bytes(n))).ok_or("image: invalid archive length")?;
    for line in index.split(|&c| c == b'\n') {
        let mut parts = line.split(|&c| c == b'\t');
        let Some(name) = parts.next().and_then(|names| names.split(|&c| c == b' ').find(|&w| is(w))) else { continue };
        let mut number = |what: &str| parts.next().and_then(|n| std::str::from_utf8(n).ok()?.parse().ok()).ok_or_else(|| format!("image: a bad {what}"));
        (whole.at, whole.len) = (whole.at + number("place")?, number("length")?);
        return Ok(Some((whole, if name.starts_with(b"*") { name.len() } else { 0 })));
    }
    Ok(None)
}
