use std::fs::File;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
use std::ops::Deref;
use std::os::unix::io::AsRawFd;

const MAGIC: &[u8; 8] = b"QNCHIMG1";
const WORD: usize = 8;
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
}

/// Writes a quench binary: the seed, then one entry per program, an image and the images linked to it. A program's bytes start on a page boundary, so the loader maps them from the file. An empty-named pad entry before each program makes that possible.
pub fn pack(out: &str, seed: &str, programs: &[(String, Vec<String>)]) -> Result<(), String> {
    let mut bytes = std::fs::read(seed).map_err(|e| format!("{seed}: {e}"))?;
    let start = bytes.len();
    for (ext, files) in programs {
        let program = files.iter().map(|file| std::fs::read(file).map_err(|e| format!("{file}: {e}"))).collect::<Result<Vec<_>, _>>()?.concat();
        let head = 1 + WORD + ext.len() + 1 + WORD;
        let pad = (PAGE - (bytes.len() + head) % PAGE) % PAGE;
        bytes.push(0);
        bytes.extend_from_slice(&(pad as u64).to_le_bytes());
        bytes.resize(bytes.len() + pad, 0);
        bytes.extend_from_slice(ext.as_bytes());
        bytes.push(0);
        bytes.extend_from_slice(&(program.len() as u64).to_le_bytes());
        bytes.extend_from_slice(&program);
    }
    bytes.extend_from_slice(&((bytes.len() - start) as u64).to_le_bytes());
    bytes.extend_from_slice(MAGIC);
    let tmp = format!("{out}.tmp-{}", std::process::id());
    std::fs::write(&tmp, &bytes).map_err(|e| format!("{tmp}: {e}"))?;
    std::fs::set_permissions(&tmp, <std::fs::Permissions as std::os::unix::fs::PermissionsExt>::from_mode(0o755)).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, out).map_err(|e| format!("{out}: {e}"))
}

pub fn program(exe: &str, ext: &str) -> Result<Option<Span>, String> {
    let mut f = std::fs::File::open(exe).map_err(|e| format!("{exe}: {e}"))?;
    let mut tail = [0u8; 2 * WORD];
    if f.seek(SeekFrom::End(-(2 * WORD as i64))).is_err() || f.read_exact(&mut tail).is_err() || &tail[WORD..] != MAGIC {
        return Ok(None);
    }
    let mut left = u64::from_le_bytes(tail[..WORD].try_into().expect("a word"));
    let end = f.stream_position().map_err(|e| e.to_string())?;
    let start = end.checked_sub(tail.len() as u64).and_then(|at| at.checked_sub(left)).ok_or("image: invalid archive length")?;
    f.seek(SeekFrom::Start(start)).map_err(|e| e.to_string())?;
    let mut f = BufReader::new(f);
    while left > 0 {
        let mut name = Vec::new();
        (&mut f).take(left).read_until(0, &mut name).map_err(|e| e.to_string())?;
        if name.pop() != Some(0) {
            return Err("image: unterminated program name".into());
        }
        let mut word = [0u8; WORD];
        f.read_exact(&mut word).map_err(|e| e.to_string())?;
        let n = u64::from_le_bytes(word);
        left = left.checked_sub(name.len() as u64 + 1 + WORD as u64)
            .and_then(|remaining| remaining.checked_sub(n)).ok_or("image: a program runs past the end")?;
        if !name.is_empty() && name.split(|&b| b == b' ').any(|w| w == ext.as_bytes()) {
            let at = f.stream_position().map_err(|e| e.to_string())?;
            if at % PAGE as u64 != 0 {
                return Err("image: a program is not page aligned".into());
            }
            return Ok(Some(Span { file: f.into_inner(), at, len: n }));
        }
        f.seek(SeekFrom::Current(n as i64)).map_err(|e| e.to_string())?;
    }
    Ok(None)
}

/// A read-only mapping of a span, for reading its header and ids. Unmapped on drop.
pub struct View {
    p: *mut u8,
    map: usize,
    len: usize,
}

impl View {
    pub fn of(span: &Span) -> Result<View, String> {
        let len = span.len as usize;
        let map = len.max(1).next_multiple_of(PAGE);
        let p = unsafe { libc::mmap(std::ptr::null_mut(), map, libc::PROT_READ, libc::MAP_PRIVATE, span.file.as_raw_fd(), span.at as libc::off_t) };
        if p == libc::MAP_FAILED {
            return Err(format!("image: cannot map: {}", std::io::Error::last_os_error()));
        }
        Ok(View { p: p.cast(), map, len })
    }

    /// The bytes, for as long as the mapping stands.
    pub fn bytes<'a>(&self) -> &'a [u8] { unsafe { std::slice::from_raw_parts(self.p, self.len) } }
}

impl Deref for View {
    type Target = [u8];
    fn deref(&self) -> &[u8] { self.bytes() }
}

impl Drop for View {
    fn drop(&mut self) { unsafe { libc::munmap(self.p.cast(), self.map) }; }
}
