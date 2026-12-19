//! Images: the startup heap built once, at `qx build` time, and mapped by the runtime from its own
//! ELF segments. The image is the process heap as the startup left it (`alloc` bumps every
//! allocation into `.qdata` while it is built), so the runtime begins with the libraries open and
//! the compilers installed, with no relocation and no file I/O.
//!
//! `snapshot` builds it (in the bootstrap binary, so code and static addresses match the runtime),
//! `segments` and `elf` place it in an executable, `adopt` takes it up at the runtime's start.

pub mod alloc;
pub mod arena;
pub mod elf;
pub mod imports;
pub mod layout;
pub mod snapshot;

#[cfg(target_os = "linux")]
use elf::{PT_LOAD, Phdr};
use elf::{PF_R, PF_W, PF_X, Segment};
use layout::{Header, MAGIC, PAGE, QCODE_BASE, QDATA_BASE, QDATA_RESERVE};

use crate::vm::Vm;
use alloc::ImageAlloc;

/// The first argument that asks the bootstrap for an image instead of a run.
pub const IMAGE_FLAG: &str = "--image";

#[cfg(target_os = "linux")]
const AT_PHDR: u64 = 3;
#[cfg(target_os = "linux")]
const AT_PHNUM: u64 = 5;

#[cfg(target_os = "linux")]
unsafe extern "C" {
    fn getauxval(kind: u64) -> u64;
}

/// Whether the running executable maps a segment at `vaddr`.
#[cfg(target_os = "linux")]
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

/// Non-Linux builds do not adopt embedded ELF `.qdata`/`.qcode` segments.
#[cfg(not(target_os = "linux"))]
fn mapped(_vaddr: usize) -> bool {
    false
}

/// The VM of the image this executable carries, with its arena served by `alloc`; None for the
/// bootstrap, which carries none. `tiers`: the run may generate machine code (hot functions become
/// regions at run time); false, nothing is generated.
pub fn adopt(alloc: &ImageAlloc, #[cfg_attr(not(feature = "clif"), allow(unused_variables))] tiers: bool) -> Option<&'static mut Vm> {
    if !mapped(QDATA_BASE) {
        return None;
    }
    let h = QDATA_BASE as *mut Header;
    // SAFETY: a mapped `.qdata` starts with its header, and this process owns it from here on.
    let h = unsafe { &mut *h };
    assert!(h.abi == imports::ABI, "image: built against another bootstrap's imports");
    alloc.serve(&mut h.arena);
    // The handlers the image's cells name, compiled into `.qcode` by `qx build`.
    #[cfg(feature = "clif")]
    if mapped(layout::QCODE_BASE) {
        // SAFETY: a mapped `.qcode` is the code image the heap was built over.
        unsafe { crate::vm::clif::adopt(layout::QCODE_BASE, tiers) }.unwrap_or_else(|e| panic!("image: .qcode: {e}"));
    }
    // The per-process part of the startup: Lua seeds its generator from the clock and the pid.
    crate::lib::random::seed_from_clock();
    // SAFETY: the image's VM, built in place.
    Some(unsafe { &mut *h.vm })
}

/// Zero runs at least this long are left out of the file (mapped as zero pages instead); shorter
/// ones cost less as file bytes than as one more segment to map.
const ZERO_RUN_PAGES: usize = 16;

/// The `.qdata` segments of an image's bytes: its runs of nonzero pages, each followed by the
/// zero pages up to the next as its zero-filled tail; the last one's runs to the end of the
/// reservation, where the arena continues.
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
    let ends = starts.iter().skip(1).copied().chain([QDATA_RESERVE / PAGE]);
    let mut segs = Vec::new();
    for (&s, e) in starts.iter().zip(ends) {
        let used = (s..e.min(pages.len())).rev().find(|&i| pages[i]).map_or(s, |i| i + 1);
        let bytes = &qdata[s * PAGE..(used * PAGE).min(qdata.len())];
        segs.push(Segment { vaddr: QDATA_BASE + s * PAGE, flags: PF_R | PF_W, bytes, memsz: (e - s) * PAGE });
    }
    segs
}

/// The `.qcode` segment of `code` (none when empty: the slot stays unmapped).
pub fn qcode_segment(code: &[u8]) -> Option<Segment<'_>> {
    (!code.is_empty()).then_some(Segment { vaddr: QCODE_BASE, flags: PF_R | PF_X, bytes: code, memsz: code.len() })
}

/// The executable: `bootstrap` carrying `code` and the `.qdata` bytes `qdata`, refused when the
/// image was built against other imports than the bootstrap's.
pub fn executable(bootstrap: &[u8], code: &[u8], qdata: &[u8]) -> Result<Vec<u8>, String> {
    let theirs = elf::section(bootstrap, imports::SECTION).and_then(imports::abi_of).ok_or("bootstrap: no import table")?;
    let at = std::mem::offset_of!(Header, magic);
    let header = qdata.get(..size_of::<Header>()).filter(|h| h[at..at + MAGIC.len()] == MAGIC).ok_or("image: not an image")?;
    let at = std::mem::offset_of!(Header, abi);
    let ours = u64::from_le_bytes(header[at..at + size_of::<u64>()].try_into().expect("8 bytes"));
    if ours != theirs {
        return Err(format!("image ABI {ours:016x} is not the bootstrap's {theirs:016x}"));
    }
    let segs: Vec<Segment> = qcode_segment(code).into_iter().chain(qdata_segments(qdata)).collect();
    elf::with_segments(bootstrap, &segs)
}

#[cfg(test)]
mod tests;
