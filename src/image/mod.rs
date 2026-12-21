//! Images: the startup heap built once, at `qx build` time, and mapped by the runtime from the
//! executable that carries it. The image is the process heap as the startup left it (`alloc` bumps
//! every allocation into `.qdata` while it is built), so the runtime begins with the libraries open
//! and the compilers installed, with no relocation and no file I/O beyond mapping.
//!
//! The image is position-independent in the bootstrap's terms: the heap holds no address of the
//! bootstrap (a native is an import index, `imports`), and the handlers' code calls the host's
//! functions through addresses written at load (`clif::link_shims`). `snapshot` builds the heap (in
//! the QX worker), `trailer` places it in an executable, and `adopt` takes it up at the
//! runtime's start.

pub mod alloc;
pub mod arena;
pub mod imports;
pub mod layout;
pub mod snapshot;
pub mod trailer;

use std::fs::File;
use std::os::fd::AsRawFd;

pub use layout::Language;
use layout::{Header, MAGIC, PAGE, QCODE_BASE, QDATA_BASE, QDATA_RESERVE};
use snapshot::{MAP_ANONYMOUS, MAP_PRIVATE, mmap};
use trailer::{EXEC, Placed, READ, Segment, WRITE};

use crate::vm::Vm;
use alloc::ImageAlloc;


/// Maps `len` bytes at `addr`, from `fd` at `off` (or anonymous when `fd` is -1): the kernel may
/// place a mapping elsewhere when `addr` is taken, which is refused.
fn map_at(addr: usize, len: usize, prot: i32, flags: i32, fd: i32, off: i64) -> Result<(), String> {
    // SAFETY: a hint for a range the image takes; the result is checked to be that range.
    let p = unsafe { mmap(addr as *mut u8, len, prot, flags, fd, off) };
    if p as usize == addr { Ok(()) } else { Err(format!("cannot map {len:#x} bytes at {addr:#x}")) }
}

/// Maps a segment of the image `file`: its file bytes, then zero pages up to its memory size.
fn map(file: &File, s: &Placed) -> Result<(), String> {
    let prot = s.prot as i32;
    let (file_len, mem_len) = (s.filesz.next_multiple_of(PAGE), s.memsz.next_multiple_of(PAGE));
    if file_len > 0 {
        map_at(s.vaddr, file_len, prot, MAP_PRIVATE, file.as_raw_fd(), s.offset as i64)?;
    }
    if mem_len > file_len {
        map_at(s.vaddr + file_len, mem_len - file_len, prot, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0)?;
    }
    Ok(())
}

/// The VM of the image this executable carries, with its arena served by `alloc`; None for the
/// bootstrap, which carries none. `tiers`: the run may generate machine code (hot functions become
/// regions at run time); false, nothing is generated.
pub fn adopt(alloc: &ImageAlloc, language: Language, #[cfg_attr(not(feature = "clif"), allow(unused_variables))] tiers: bool) -> Option<(&'static mut Vm, crate::value::Value)> {
    let file = File::open(std::env::current_exe().ok()?).ok()?;
    let segs = trailer::read(&file).unwrap_or_else(|e| panic!("image: {e}"))?;
    #[cfg(feature = "clif")]
    let mut code = None;
    assert!(segs.iter().any(|s| s.vaddr == QDATA_BASE && s.language == language as usize), "image: missing language heap");
    for s in segs.iter().filter(|s| s.language == 0 || s.language == language as usize) {
        // The handlers' code is mapped writable, for the loader to write its shim calls, then sealed.
        #[cfg(feature = "clif")]
        if s.vaddr == QCODE_BASE {
            let len = s.filesz.next_multiple_of(PAGE);
            map_at(s.vaddr, len, (READ | WRITE) as i32, MAP_PRIVATE, file.as_raw_fd(), s.offset as i64).unwrap_or_else(|e| panic!("image: .qcode: {e}"));
            code = Some(len);
            continue;
        }
        map(&file, s).unwrap_or_else(|e| panic!("image: {e}"));
    }
    let h = QDATA_BASE as *mut Header;
    // SAFETY: a mapped `.qdata` starts with its header, and this process owns it from here on.
    let h = unsafe { &mut *h };
    assert_eq!(h.magic, MAGIC, "image format mismatch");
    assert!(h.abi == imports::ABI, "image: built against another bootstrap's imports");
    alloc.serve(&mut h.arena);
    // The handlers the image's cells name, compiled into `.qcode` by `qx build`.
    #[cfg(feature = "clif")]
    if let Some(len) = code {
        // SAFETY: the `.qcode` just mapped is the code image the heap was built over.
        unsafe { crate::vm::clif::adopt(QCODE_BASE, tiers) }.unwrap_or_else(|e| panic!("image: .qcode: {e}"));
        // SAFETY: the pages of the image's code, written above and not again.
        if unsafe { libc::mprotect(QCODE_BASE as *mut _, len, (READ | EXEC) as i32) } != 0 {
            panic!("image: .qcode: cannot be sealed executable");
        }
    }
    // The per-process part of the startup: Lua seeds its generator from the clock and the pid.
    crate::lib::random::seed_from_clock();
    // SAFETY: the image's VM, built in place; empty hash tables carry a process-local sentinel
    // that must be re-seated where the image is adopted.
    let vm = unsafe { &mut *h.vm };
    vm.after_image_adopt();
    Some((vm, h.compiler))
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
        segs.push(Segment { language: 0, vaddr: QDATA_BASE + s * PAGE, prot: READ | WRITE, bytes, memsz: (e - s) * PAGE });
    }
    segs
}

/// The `.qcode` segment of `code` (none when empty: the slot stays unmapped).
pub fn qcode_segment(code: &[u8]) -> Option<Segment<'_>> {
    (!code.is_empty()).then_some(Segment { language: 0, vaddr: QCODE_BASE, prot: READ | EXEC, bytes: code, memsz: code.len() })
}

/// The executable: `bootstrap` carrying `code` and the `.qdata` bytes `qdata`, refused when the
/// image was built against other imports than this build's.
pub fn executable(bootstrap: &[u8], code: &[u8], heaps: &[(Language, Vec<u8>)]) -> Result<Vec<u8>, String> {
    if trailer::carried(bootstrap) {
        return Err("bootstrap: already carries an image".into());
    }
    let mut segs: Vec<_> = qcode_segment(code).into_iter().collect();
    for (language, data) in heaps {
        validate(data)?;
        segs.extend(qdata_segments(data).into_iter().map(|s| Segment { language: *language as usize, ..s }));
    }
    Ok(trailer::with_segments(bootstrap, &segs))
}

fn validate(qdata: &[u8]) -> Result<(), String> {
    let at = std::mem::offset_of!(Header, magic);
    let header = qdata.get(..size_of::<Header>()).filter(|h| h[at..at + MAGIC.len()] == MAGIC).ok_or("image: not an image")?;
    let at = std::mem::offset_of!(Header, abi);
    let ours = u64::from_le_bytes(header[at..at + size_of::<u64>()].try_into().expect("8 bytes"));
    if ours != imports::ABI {
        return Err(format!("image ABI {ours:016x} is not the bootstrap's {:016x}", imports::ABI));
    }
    Ok(())
}

#[cfg(test)]
mod tests;
