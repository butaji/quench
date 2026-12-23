use std::fs::File;
use std::os::fd::AsRawFd;

const MAGIC: &[u8; 8] = b"QNCHIMG2";
/// The length of the index and the magic end the file.
const TAIL: usize = 16;
const PAGE: usize = crate::clif::code::PAGE;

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

/// Writes a quench binary: the seed, then the programs, an image and the images linked to it each, then one line per program that says where it is. A program starts on a page boundary, so the loader maps it from the file.
pub fn pack(out: &str, seed: &str, programs: &[(String, Vec<String>)]) -> Result<(), String> {
    let read = |file: &str| std::fs::read(file).map_err(|e| format!("{file}: {e}"));
    let (mut bytes, mut index) = (read(seed)?, String::new());
    for (ext, files) in programs {
        bytes.resize(bytes.len().next_multiple_of(PAGE), 0);
        let at = bytes.len();
        for file in files { bytes.extend(read(file)?) }
        index += &format!("{ext}\t{at}\t{}\n", bytes.len() - at);
    }
    bytes.extend_from_slice(index.as_bytes());
    bytes.extend_from_slice(&index.len().to_le_bytes());
    bytes.extend_from_slice(MAGIC);
    let tmp = format!("{out}.tmp-{}", std::process::id());
    std::fs::write(&tmp, &bytes).map_err(|e| format!("{tmp}: {e}"))?;
    std::fs::set_permissions(&tmp, <std::fs::Permissions as std::os::unix::fs::PermissionsExt>::from_mode(0o755)).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, out).map_err(|e| format!("{out}: {e}"))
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
