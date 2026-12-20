//! The image an executable carries: its bytes, then the image's segments (each at a page-aligned
//! offset), then a table of them and a footer. The runtime reads the footer from the end of its own
//! executable and maps the segments from it, so one format serves ELF and Mach-O alike and nothing
//! of the bootstrap is rewritten: the executable runs as the bootstrap does, and the trailer is data
//! past its last segment.

use std::fs::File;
use std::io;
use std::os::unix::fs::FileExt;

use super::layout::PAGE;

/// The protections of a segment: the `PROT_*` bits of `mmap`, the same on Linux and macOS.
pub const READ: u64 = 1;
pub const WRITE: u64 = 2;
pub const EXEC: u64 = 4;

const MAGIC: [u8; 8] = *b"QLTRAIL2";
/// A table entry: the address, the file offset, the file size, the memory size, protections and heap selector.
const ENTRY: usize = 6 * size_of::<u64>();
/// The footer: the entry count, then the magic.
const FOOTER: usize = size_of::<u64>() + MAGIC.len();

/// A segment to add: `bytes` at `vaddr`, zero-filled up to `memsz`.
pub struct Segment<'a> {
    pub language: usize,
    pub vaddr: usize,
    pub prot: u64,
    pub bytes: &'a [u8],
    pub memsz: usize,
}

/// A segment as the executable holds it: `filesz` bytes at file `offset`, mapped at `vaddr` and
/// zero-filled up to `memsz`.
#[derive(Clone, Copy)]
pub struct Placed {
    pub language: usize,
    pub vaddr: usize,
    pub prot: u64,
    pub offset: usize,
    pub filesz: usize,
    pub memsz: usize,
}

fn pad(out: &mut Vec<u8>) {
    out.resize(out.len().next_multiple_of(PAGE), 0);
}

/// Whether `exe` already carries an image.
pub fn carried(exe: &[u8]) -> bool {
    exe.ends_with(&MAGIC)
}

/// `bootstrap` with `segs` appended, and their table.
pub fn with_segments(bootstrap: &[u8], segs: &[Segment]) -> Vec<u8> {
    let mut out = bootstrap.to_vec();
    let mut table = Vec::with_capacity(segs.len() * ENTRY);
    for s in segs {
        pad(&mut out);
        let offset = out.len();
        out.extend_from_slice(s.bytes);
        for w in [s.vaddr, offset, s.bytes.len(), s.memsz, s.prot as usize, s.language] {
            table.extend((w as u64).to_le_bytes());
        }
    }
    out.extend(table);
    out.extend((segs.len() as u64).to_le_bytes());
    out.extend(MAGIC);
    out
}

fn word(b: &[u8], i: usize) -> usize {
    u64::from_le_bytes(b[i * 8..i * 8 + 8].try_into().expect("8 bytes")) as usize
}

/// The segments of the image `file` carries; None when it carries none.
pub fn read(file: &File) -> io::Result<Option<Vec<Placed>>> {
    let len = file.metadata()?.len() as usize;
    if len < FOOTER {
        return Ok(None);
    }
    let mut footer = [0u8; FOOTER];
    file.read_exact_at(&mut footer, (len - FOOTER) as u64)?;
    if footer[FOOTER - MAGIC.len()..] != MAGIC {
        return Ok(None);
    }
    let n = word(&footer, 0);
    let at = len.checked_sub(FOOTER + n * ENTRY).ok_or_else(|| io::Error::other("image: a trailer past the file"))?;
    let mut table = vec![0u8; n * ENTRY];
    file.read_exact_at(&mut table, at as u64)?;
    let entry = |e: &[u8; ENTRY]| Placed { language: word(e, 5), vaddr: word(e, 0), offset: word(e, 1), filesz: word(e, 2), memsz: word(e, 3), prot: word(e, 4) as u64 };
    Ok(Some(table.as_chunks::<ENTRY>().0.iter().map(entry).collect()))
}
