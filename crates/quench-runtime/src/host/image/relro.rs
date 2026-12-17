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
const PAGEMAP_ENTRY_BYTES: usize = std::mem::size_of::<u64>();

/// A `PAGEMAP_PATH` entry's bits (Documentation/admin-guide/mm/pagemap.rst): the page is
/// resident, swapped out, or a file page (or shared anonymous).
const PAGEMAP_PRESENT: u64 = 1 << 63;
const PAGEMAP_SWAPPED: u64 = 1 << 62;
const PAGEMAP_FILE: u64 = 1 << 61;

/// The runs of pages from `start` to `end` (page-aligned) that hold their file's contents:
/// resident file pages and pages never faulted in, not private copies; none when the page map
/// cannot be read.
fn file_page_runs(start: usize, end: usize) -> Vec<(usize, usize)> {
    use std::os::unix::fs::FileExt;
    let page = page_size();
    let mut entries = vec![0; (end - start) / page * PAGEMAP_ENTRY_BYTES];
    let offset = (start / page * PAGEMAP_ENTRY_BYTES) as u64;
    let read =
        std::fs::File::open(PAGEMAP_PATH).and_then(|map| map.read_exact_at(&mut entries, offset));
    if read.is_err() {
        return Vec::new();
    }
    let mut runs: Vec<(usize, usize)> = Vec::new();
    for (index, entry) in entries.as_chunks::<PAGEMAP_ENTRY_BYTES>().0.iter().enumerate() {
        let entry = u64::from_le_bytes(*entry);
        let private = entry & PAGEMAP_SWAPPED != 0
            || entry & (PAGEMAP_PRESENT | PAGEMAP_FILE) == PAGEMAP_PRESENT;
        if private {
            continue;
        }
        let address = start + index * page;
        match runs.last_mut() {
            Some(run) if run.1 == address => run.1 += page,
            _ => runs.push((address, address + page)),
        }
    }
    runs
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
mod tests {
    /// A private file mapping's written page is a private copy, left out of the runs; a page
    /// read and a page never touched both still hold the file's contents.
    #[test]
    fn file_page_runs_leave_out_written_pages() {
        let page = super::super::page_size();
        let pages = 3;
        let (path, start) = map_test_file(page * pages);
        // SAFETY: both pages lie in the mapping above.
        unsafe {
            std::ptr::write_volatile((start + page) as *mut u8, 2);
            std::ptr::read_volatile((start + 2 * page) as *const u8);
        }
        let runs = super::file_page_runs(start, start + page * pages);
        // SAFETY: the mapping above, no longer used.
        unsafe {
            libc::munmap(start as *mut libc::c_void, page * pages);
        }
        std::fs::remove_file(&path).unwrap();
        assert_eq!(runs, [(start, start + page), (start + 2 * page, start + 3 * page)]);
    }

    /// Maps `length` bytes of a new file, filled with ones, read-write and private: the path of
    /// the file and the mapping's address.
    fn map_test_file(length: usize) -> (std::path::PathBuf, usize) {
        use std::io::Write;
        use std::os::fd::AsRawFd;
        let path =
            std::env::temp_dir().join(format!("quench-file-page-runs-{}", std::process::id()));
        std::fs::File::create(&path).and_then(|mut file| file.write_all(&vec![1; length])).unwrap();
        let file = std::fs::File::open(&path).unwrap();
        // SAFETY: a fresh private mapping of the file, unmapped by the test.
        let start = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                length,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_PRIVATE,
                file.as_raw_fd(),
                0,
            )
        };
        assert_ne!(start, libc::MAP_FAILED);
        (path, start as usize)
    }
}
