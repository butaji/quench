use std::fs::File;
use std::os::fd::{AsRawFd, FromRawFd};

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
    /// The file at PATH, whose bytes go to the system as they are: no other form of the text is made or checked.
    pub fn whole(path: impl AsRef<[u8]>) -> Result<Span, String> {
        let fd = std::ffi::CString::new(path.as_ref()).map_or(-1, |p| unsafe { libc::open(p.as_ptr(), libc::O_RDONLY | libc::O_CLOEXEC) });
        if fd < 0 { return Err(format!("{}: {}", String::from_utf8_lossy(path.as_ref()), std::io::Error::last_os_error())) }
        let file = unsafe { File::from_raw_fd(fd) };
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

/// The program for files that end with EXT, if EXE holds one.
pub fn program(exe: &str, ext: &str) -> Result<Option<Span>, String> {
    let mut whole = Span::whole(exe)?;
    let before = |end: usize, n: usize| (whole.len as usize).checked_sub(end + n).and_then(|at| whole.read(at, n).ok());
    let Some(tail) = before(0, TAIL).filter(|t| t.ends_with(MAGIC)) else { return Ok(None) };
    let index = tail.first_chunk().and_then(|&n| before(TAIL, usize::from_le_bytes(n))).ok_or("image: invalid archive length")?;
    for line in String::from_utf8_lossy(&index).lines() {
        if let [names, at, len] = line.split('\t').collect::<Vec<_>>()[..] && names.split(' ').any(|w| w == ext) {
            (whole.at, whole.len) = (at.parse().map_err(|_| "image: a bad place")?, len.parse().map_err(|_| "image: a bad length")?);
            return Ok(Some(whole));
        }
    }
    Ok(None)
}
