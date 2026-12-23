use std::fs::File;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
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

    pub fn read(&self, at: usize, to: *mut u8, n: usize) -> Result<(), String> {
        let got = unsafe { libc::pread(self.file.as_raw_fd(), to.cast(), n, (self.at + at as u64) as libc::off_t) };
        if got == n as isize { Ok(()) } else { Err("not a native image".into()) }
    }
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
