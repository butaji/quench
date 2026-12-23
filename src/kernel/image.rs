use std::fs::File;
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

/// The folder, as paths see it, of the programs packed in the running binary.
pub const OWN: &str = "/proc/self/exe/";

/// The bytes of the file at PATH, or of a program in OWN.
pub fn read(path: &str) -> Result<Vec<u8>, String> {
    if path.starts_with(OWN) { View::of(&Span::whole(path)?).map(|v| v.to_vec()) } else { std::fs::read(path).map_err(|e| format!("{path}: {e}")) }
}

impl Span {
    pub fn whole(path: &str) -> Result<Span, String> {
        if let Some(name) = path.strip_prefix(OWN) {
            return program(name)?.ok_or_else(|| format!("this quench was built without {name}"));
        }
        let file = File::open(path).map_err(|e| format!("{path}: {e}"))?;
        let len = file.metadata().map_err(|e| e.to_string())?.len();
        Ok(Span { file, at: 0, len })
    }
}

/// Writes a quench binary: SEED without the programs it holds, then one entry per program, an image and the images linked to it. Of a file that holds more images only the first counts. A program's bytes start on a page boundary, so the loader maps them from the file. An empty-named pad entry before each program makes that possible.
pub fn pack(out: &str, seed: &str, programs: &[(String, Vec<String>)]) -> Result<(), String> {
    let mut bytes = std::fs::read(seed).map_err(|e| format!("{seed}: {e}"))?;
    let start = packed(&bytes).unwrap_or(bytes.len());
    bytes.truncate(start);
    for (ext, files) in programs {
        let program = files.iter().map(|file| read(file).map(|mut b| { b.truncate(super::native::layout(&b).map_or(b.len(), |l| l[3])); b })).collect::<Result<Vec<_>, _>>()?.concat();
        let at = bytes.len() + 1 + WORD + ext.len() + 1 + WORD;
        for (name, body) in [("", vec![0; at.next_multiple_of(PAGE) - at]), (ext, program)] {
            bytes.extend([name.as_bytes(), &[0], &(body.len() as u64).to_le_bytes(), &body].concat());
        }
    }
    bytes.extend_from_slice(&((bytes.len() - start) as u64).to_le_bytes());
    bytes.extend_from_slice(MAGIC);
    let tmp = format!("{out}.tmp-{}", std::process::id());
    std::fs::write(&tmp, &bytes).map_err(|e| format!("{tmp}: {e}"))?;
    std::fs::set_permissions(&tmp, <std::fs::Permissions as std::os::unix::fs::PermissionsExt>::from_mode(0o755)).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, out).map_err(|e| format!("{out}: {e}"))
}

/// Where the programs in a quench binary start.
fn packed(all: &[u8]) -> Option<usize> {
    let (rest, len) = all.strip_suffix(MAGIC)?.split_last_chunk::<WORD>()?;
    rest.len().checked_sub(u64::from_le_bytes(*len) as usize)
}

/// The program of the running binary that EXT names.
pub fn program(ext: &str) -> Result<Option<Span>, String> {
    let all = Span::whole(&std::env::current_exe().map_err(|e| e.to_string())?.to_string_lossy())?;
    let view = View::of(&all)?;
    let Some(mut left) = packed(&view).map(|at| &view[at..view.len() - 2 * WORD]) else { return Ok(None) };
    while let Some(n) = left.iter().position(|&b| b == 0) {
        let (len, rest) = left[n + 1..].split_first_chunk::<WORD>().ok_or("image: a program without a length")?;
        let (program, next) = rest.split_at_checked(u64::from_le_bytes(*len) as usize).ok_or("image: a program runs past the end")?;
        if n > 0 && left[..n].split(|&b| b == b' ').any(|w| w == ext.as_bytes()) {
            let at = program.as_ptr() as usize - view.as_ptr() as usize;
            if at % PAGE != 0 { return Err("image: a program is not page aligned".into()) }
            return Ok(Some(Span { file: all.file, at: at as u64, len: program.len() as u64 }));
        }
        left = next;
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

    /// The bytes, mapped for as long as the process runs.
    pub fn kept(self) -> &'static [u8] { let v = std::mem::ManuallyDrop::new(self); unsafe { std::slice::from_raw_parts(v.p, v.len) } }
}

impl Deref for View {
    type Target = [u8];
    fn deref(&self) -> &[u8] { unsafe { std::slice::from_raw_parts(self.p, self.len) } }
}

impl Drop for View {
    fn drop(&mut self) { unsafe { libc::munmap(self.p.cast(), self.map) }; }
}
