//! Images: the startup heap built once, at `qx build` time, and mapped by the runtime from its own
//! ELF segments. The image is the process heap as the startup left it (`alloc` bumps every
//! allocation into `.qdata` while it is built), so the runtime begins with the libraries open and
//! the compilers installed, with no relocation and no file I/O.
//!
//! `snapshot` builds it (in the bootstrap binary, so code and static addresses match the runtime),
//! `segments` and `elf` place it in an executable, `adopt` takes it up at the runtime's start.

pub mod alloc;
pub mod elf;
pub mod layout;
pub mod snapshot;
pub mod words;

use elf::{PF_R, PF_W, PF_X, PT_LOAD, Phdr, Segment};
use layout::{Header, MAGIC, PAGE, QCODE_BASE, QDATA_BASE};

use crate::vm::Vm;

/// `getauxval` keys: the address and count of the running executable's program headers.
const AT_PHDR: u64 = 3;
const AT_PHNUM: u64 = 5;

unsafe extern "C" {
    fn getauxval(kind: u64) -> u64;
}

/// Whether the running executable maps a segment at `vaddr`.
fn mapped(vaddr: usize) -> bool {
    // SAFETY: the kernel's auxiliary vector names the mapped program header table.
    let (at, n) = unsafe { (getauxval(AT_PHDR) as usize, getauxval(AT_PHNUM) as usize) };
    (0..n).any(|i| {
        // SAFETY: `n` headers of `PHDR_SIZE` bytes at `at`, mapped by the kernel.
        let b = unsafe { &*((at + i * elf::PHDR_SIZE) as *const [u8; elf::PHDR_SIZE]) };
        let p = Phdr::read(b);
        p.kind == PT_LOAD && p.vaddr as usize == vaddr
    })
}

/// The VM of the image this executable carries, with its thread state restored; None for the
/// bootstrap, which carries none.
pub fn adopt() -> Option<&'static mut Vm> {
    if !mapped(QDATA_BASE) {
        return None;
    }
    // SAFETY: a mapped `.qdata` starts with its header.
    let h = unsafe { &*(QDATA_BASE as *const Header) };
    assert!(h.magic == MAGIC, "image: .qdata of another format");
    words::restore(&h.words);
    // The per-process part of the startup: Lua seeds its generator from the clock and the pid.
    crate::lib::random::seed_from_clock();
    // SAFETY: the image's VM, built in place and owned by this process from here on.
    Some(unsafe { &mut *h.vm })
}

/// Zero runs at least this long are left out of the file (mapped as zero pages instead); shorter
/// ones cost less as file bytes than as one more segment to map.
const ZERO_RUN_PAGES: usize = 16;

/// The `.qdata` segments of an image's bytes: its runs of nonzero pages, each followed by the
/// zero pages up to the next as its zero-filled tail.
pub fn qdata_segments(qdata: &[u8]) -> Vec<Segment<'_>> {
    let pages: Vec<bool> = qdata.chunks(PAGE).map(|p| p.iter().any(|&b| b != 0)).collect();
    let mut starts = vec![0];
    let mut zeros = 0;
    for (i, &used) in pages.iter().enumerate() {
        if used && zeros >= ZERO_RUN_PAGES {
            starts.push(i);
        }
        zeros = if used { 0 } else { zeros + 1 };
    }
    let ends = starts.iter().skip(1).copied().chain([pages.len()]);
    let mut segs = Vec::new();
    for (&s, e) in starts.iter().zip(ends) {
        let used = (s..e).rev().find(|&i| pages[i]).map_or(s, |i| i + 1);
        let bytes = &qdata[s * PAGE..(used * PAGE).min(qdata.len())];
        segs.push(Segment { vaddr: QDATA_BASE + s * PAGE, flags: PF_R | PF_W, bytes, memsz: (e - s) * PAGE });
    }
    segs
}

/// The `.qcode` segment of `code` (none when empty: the slot stays unmapped).
pub fn qcode_segment(code: &[u8]) -> Option<Segment<'_>> {
    (!code.is_empty()).then_some(Segment { vaddr: QCODE_BASE, flags: PF_R | PF_X, bytes: code, memsz: code.len() })
}

/// The executable: `bootstrap` carrying `code` and the `.qdata` bytes `qdata`.
pub fn executable(bootstrap: &[u8], code: &[u8], qdata: &[u8]) -> Result<Vec<u8>, String> {
    let segs: Vec<Segment> = qcode_segment(code).into_iter().chain(qdata_segments(qdata)).collect();
    elf::with_segments(bootstrap, &segs)
}

#[cfg(test)]
mod tests;
