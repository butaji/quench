use super::page_size;
use quench_stack::lazy::{Compute, SharedLazy};

/// The page ranges of the executable's RELRO data its loader never wrote. The loader writes
/// relocations into that range and then makes it read-only, so it lies in a writable segment
/// that `release_clean` leaves out. A static executable's relocations fill only its
/// `.got.plt` (IFUNC targets), and the rest of the range stays clean file pages, which
/// start-up's reads fault in with their neighbours before `map_touched_pages_only` turns that
/// off: 196 KiB resident for an empty script, 16 KiB of them written (bolted static x86_64,
/// 2026-10-24). The kernel's page map tells written pages, now private, from file pages. Once
/// the range is read-only no page can become private, so the ranges found at the first
/// release hold for the process's life. Only the executable is read: its loader finished
/// before `main`, while a library loading on another thread may not have written its
/// relocations yet.
pub(super) fn unwritten_relro_pages() -> &'static [(usize, usize)] {
    static PAGES: SharedLazy<Compute<Vec<(usize, usize)>>> = SharedLazy::computed(|| {
        executable_relro().map_or_else(Vec::new, |(start, end)| file_page_runs(start, end))
    });
    PAGES.get(())
}

/// The process's own page map: one little-endian entry per virtual page.
const PAGEMAP_PATH: &str = "/proc/self/pagemap";

/// The bytes of a `PAGEMAP_PATH` entry.
pub(super) const PAGEMAP_ENTRY_BYTES: usize = std::mem::size_of::<u64>();

/// A `PAGEMAP_PATH` entry's bits (Documentation/admin-guide/mm/pagemap.rst): the page is
/// resident, swapped out, or a file page (or shared anonymous).
pub(super) const PAGEMAP_PRESENT: u64 = 1 << 63;
const PAGEMAP_SWAPPED: u64 = 1 << 62;
const PAGEMAP_FILE: u64 = 1 << 61;

/// The runs of pages from `start` to `end` (page-aligned) that hold their file's contents:
/// resident file pages and pages never faulted in, not private copies; none when the page map
/// cannot be read.
fn file_page_runs(start: usize, end: usize) -> Vec<(usize, usize)> {
    use std::os::unix::fs::FileExt;
    let page = page_size();
    let mut storage = Box::<[u8]>::new_uninit_slice((end - start) / page * PAGEMAP_ENTRY_BYTES);
    let mut entries = std::io::BorrowedBuf::from(&mut *storage);
    let offset = (start / page * PAGEMAP_ENTRY_BYTES) as u64;
    let read = std::fs::File::open(PAGEMAP_PATH)
        .and_then(|map| map.read_buf_exact_at(entries.unfilled(), offset));
    if read.is_err() {
        return Vec::new();
    }
    clean_runs(entries.filled().as_chunks().0, start, page)
}

type PageEntry = [u8; PAGEMAP_ENTRY_BYTES];

/// Only a private page can end a run. A present file page and an absent
/// page both leave it open. Swapped pages always keep their contents.
fn clean_runs(entries: &[PageEntry], start: usize, page: usize) -> Vec<(usize, usize)> {
    let mut runs = Vec::new();
    let mut first = 0;
    let mut close = |index| {
        if first < index {
            runs.push((start + first * page, start + index * page));
        }
        first = index + 1;
    };
    let (groups, tail) = entries.as_chunks::<GROUP>();
    for (group, entries) in groups.iter().enumerate() {
        // Reduce the flags in parallel. Only groups containing private pages
        // need individual boundaries, and those reuse the same flags.
        let flags = entries.map(private_bits);
        if flags.iter().fold(0, |all, bits| all | bits) != 0 {
            for (slot, bits) in flags.iter().enumerate() {
                if *bits != 0 {
                    close(group * GROUP + slot);
                }
            }
        }
    }
    for (slot, entry) in tail.iter().enumerate() {
        if private_bits(*entry) != 0 {
            close(groups.len() * GROUP + slot);
        }
    }
    close(entries.len());
    runs
}

/// Two cache lines of pagemap entries. LLVM can reduce them using packed
/// integer operations even on the baseline x86-64 target.
const GROUP: usize = 16;

/// Align the file flag with the present flag before combining entries.
fn private_bits(entry: PageEntry) -> u64 {
    let word = u64::from_le_bytes(entry);
    let file = (word & PAGEMAP_FILE) << (PAGEMAP_PRESENT.ilog2() - PAGEMAP_FILE.ilog2());
    word & (PAGEMAP_SWAPPED | (PAGEMAP_PRESENT & !file))
}

/// The whole pages of the executable's RELRO range (`PT_GNU_RELRO`), whose partial first and
/// last pages it shares with its segment's other data.
fn executable_relro() -> Option<(usize, usize)> {
    unsafe extern "C" fn visit(
        info: *mut libc::dl_phdr_info,
        _size: libc::size_t,
        found: *mut libc::c_void,
    ) -> libc::c_int {
        // SAFETY: the loader passes a valid record for each object, and `found` is the option
        // below for the duration of the call.
        let (info, found) = unsafe { (&*info, &mut *found.cast::<Option<(usize, usize)>>()) };
        // SAFETY: a non-null name is a NUL-terminated string the loader owns.
        let executable = !info.dlpi_name.is_null() && unsafe { *info.dlpi_name } == 0;
        if !executable || info.dlpi_phdr.is_null() {
            return 0;
        }
        // SAFETY: `dlpi_phdr` points at `dlpi_phnum` program headers.
        let headers = unsafe { std::slice::from_raw_parts(info.dlpi_phdr, info.dlpi_phnum.into()) };
        let page = page_size();
        *found = headers.iter().find(|header| header.p_type == libc::PT_GNU_RELRO).map(|header| {
            let start = info.dlpi_addr as usize + header.p_vaddr as usize;
            let end = start + header.p_memsz as usize;
            (start.next_multiple_of(page), end - end % page)
        });
        // The executable is the first object; the walk stops at it.
        1
    }
    let mut found = None;
    // SAFETY: `visit` only reads the records and writes the option.
    unsafe {
        libc::dl_iterate_phdr(Some(visit), (&raw mut found).cast());
    }
    found.filter(|(start, end)| start < end)
}

#[cfg(test)]
#[path = "relro/tests.rs"]
mod tests;
