//! The loaded segments a release reaches, from the loader's program headers, and the page map
//! that tells a mapping's file pages from its private copies.

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
use super::*;
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
use quench_stack::lazy::{Block, SharedLazy};
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
use std::convert::Infallible;

/// Discards the pages of `kind`'s segments: clean file pages, which the next touch reads back.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub(super) fn release_segments(kind: ReleasedSegment) {
    for (start, end) in loaded_segments(kind) {
        discard_file_pages(start, end - start);
    }
}

/// The loaded segments a release reaches, by the loader's program headers.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ReleasedSegment {
    /// Every non-writable segment of the executable, and every library's code segment: clean
    /// file pages a release discards (`release_read_only_pages`).
    Clean,
    /// Every library's non-writable data segment, which `release_read_only_code_and_data`
    /// pages out. A library's RELRO pages lie in its writable segment, and the executable's
    /// read-only data is `Clean`. The read-only file mappings had been found by parsing the
    /// whole mapping table, a line per compile-cache entry: 4.9% of the undici npm scenario's
    /// instructions (x86_64, 2026-10-22).
    LibraryData,
    /// Every non-writable segment of the executable and every library, and each one's RELRO
    /// range, read-only once the loader has relocated it: the read-only file mappings
    /// `map_touched_pages_only` registers. Read from the mapping table, they had cost every
    /// start the kernel's formatting of it and its parse (0.05 ms of a 2.5 ms start, P0, 2026-11-29).
    Registered,
}

/// The page-aligned address ranges of the segments `kind` names, from the loader's own table,
/// which names the executable with an empty string. The kernel's vDSO, whose name is not a
/// path, is left out. Each segment is released on its own: one range across the executable's segments spans
/// the unmapped page between them, and the kernel then rejects it. Releases run at every
/// collection, and reading `MAPS_PATH` for them made the kernel format, and the host parse,
/// the whole mapping table each time (about 4% of a `require('util')` run).
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub(super) fn loaded_segments(kind: ReleasedSegment) -> Vec<(usize, usize)> {
    let mut found = (kind, Vec::new());
    // SAFETY: `visit_object` only reads the records and pushes onto the pair's segments.
    unsafe {
        libc::dl_iterate_phdr(Some(visit_object), (&raw mut found).cast());
    }
    found.1
}

/// The loader's callback for each object (`loaded_segments`): pushes the ranges of the segments
/// that the kind in `found` releases, from the executable and from the libraries.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
unsafe extern "C" fn visit_object(
    info: *mut libc::dl_phdr_info,
    _size: libc::size_t,
    found: *mut libc::c_void,
) -> libc::c_int {
    // SAFETY: the loader passes a valid record for each object, and `found` is the pair
    // below for the duration of the call.
    let (info, (kind, segments)) = unsafe {
        (
            &*info,
            &mut *found.cast::<(ReleasedSegment, Vec<(usize, usize)>)>(),
        )
    };
    // SAFETY: a non-null name is a NUL-terminated string the loader owns.
    let first = (!info.dlpi_name.is_null()).then(|| unsafe { *info.dlpi_name });
    let executable = first == Some(0);
    let library = first == Some(b'/' as libc::c_char);
    if !(executable || library) || info.dlpi_phdr.is_null() {
        return 0;
    }
    // SAFETY: `dlpi_phdr` points at `dlpi_phnum` program headers.
    let headers = unsafe { std::slice::from_raw_parts(info.dlpi_phdr, info.dlpi_phnum.into()) };
    let page = page_size();
    segments.extend(
        headers
            .iter()
            .filter_map(|header| released_range(info, header, *kind, page, executable, library)),
    );
    0
}

/// The page range of `header`, a program header of the object `info`, when `kind` releases it
/// (`segment_is_released`): whole pages, from the page its segment starts in.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn released_range(
    info: &libc::dl_phdr_info,
    header: &libc::Elf64_Phdr,
    kind: ReleasedSegment,
    page: usize,
    executable: bool,
    library: bool,
) -> Option<(usize, usize)> {
    let relro = header.p_type == libc::PT_GNU_RELRO;
    let wanted = segment_is_released(kind, executable, library, header);
    let start = info.dlpi_addr as usize + header.p_vaddr as usize;
    let end = start + header.p_memsz as usize;
    // The loader protects a RELRO range's whole pages only (`_dl_protect_relro`).
    let end = if relro {
        end - end % page
    } else {
        end.next_multiple_of(page)
    };
    (wanted && end > start - start % page).then_some((start - start % page, end))
}

/// Whether the program header `header` of an object is a segment `kind` releases: the object is
/// the executable (`executable`) or a library (`library`).
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn segment_is_released(
    kind: ReleasedSegment,
    executable: bool,
    library: bool,
    header: &libc::Elf64_Phdr,
) -> bool {
    let code = header.p_flags & libc::PF_X != 0;
    let read_only = header.p_type == libc::PT_LOAD && header.p_flags & libc::PF_W == 0;
    let relro = header.p_type == libc::PT_GNU_RELRO;
    match kind {
        ReleasedSegment::Registered => read_only || relro,
        ReleasedSegment::Clean | ReleasedSegment::LibraryData => {
            read_only && role_admits(kind, executable, library, code)
        }
    }
}

/// Whether a read-only segment of the given role is one a `kind` other than `Registered` releases:
/// the executable's code or data, or a library's data.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn role_admits(kind: ReleasedSegment, executable: bool, library: bool, code: bool) -> bool {
    match kind {
        ReleasedSegment::Clean => executable || code,
        ReleasedSegment::LibraryData => library && !code,
        ReleasedSegment::Registered => false,
    }
}

/// The page ranges of the executable's RELRO data its loader never wrote. The loader writes
/// relocations into that range and then makes it read-only, so it lies in a writable segment
/// that `ReleasedSegment::Clean` leaves out. A static executable's relocations fill only its
/// `.got.plt` (IFUNC targets), and the rest of the range stays clean file pages, which
/// start-up's reads fault in with their neighbours before `map_touched_pages_only` turns that
/// off: 196 KiB resident for an empty script, 16 KiB of them written (bolted static x86_64,
/// 2026-10-24). The kernel's page map tells written pages, now private, from file pages. Once
/// the range is read-only no page can become private, so the ranges found at the first
/// release hold for the process's life. Only the executable is read: its loader finished
/// before `main`, while a library loading on another thread may not have written its
/// relocations yet.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub(super) fn unwritten_relro_pages() -> &'static [(usize, usize)] {
    struct UnwrittenRelroPages;
    impl Block for UnwrittenRelroPages {
        type Source = ();
        type Ready = Vec<(usize, usize)>;
        type Ctx<'c> = ();
        type Error = Infallible;

        fn materialize((): &(), (): ()) -> Result<Vec<(usize, usize)>, Infallible> {
            Ok(executable_relro().map_or_else(Vec::new, |(start, end)| file_page_runs(start, end)))
        }
    }
    static PAGES: SharedLazy<UnwrittenRelroPages> = SharedLazy::new(());
    PAGES.get(())
}

/// The process's own page map: one little-endian entry per virtual page.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
const PAGEMAP_PATH: &str = "/proc/self/pagemap";

/// The bytes of a `PAGEMAP_PATH` entry.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
const PAGEMAP_ENTRY_BYTES: usize = std::mem::size_of::<u64>();

/// A `PAGEMAP_PATH` entry's bits (Documentation/admin-guide/mm/pagemap.rst): the page is
/// resident, swapped out, or a file page (or shared anonymous).
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
const PAGEMAP_PRESENT: u64 = 1 << 63;
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
const PAGEMAP_SWAPPED: u64 = 1 << 62;
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
const PAGEMAP_FILE: u64 = 1 << 61;

/// The runs of pages from `start` to `end` (page-aligned) that hold their file's contents:
/// resident file pages and pages never faulted in, not private copies; none when the page map
/// cannot be read.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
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
    for (index, entry) in entries
        .as_chunks::<PAGEMAP_ENTRY_BYTES>()
        .0
        .iter()
        .enumerate()
    {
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
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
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
        *found = headers
            .iter()
            .find(|header| header.p_type == libc::PT_GNU_RELRO)
            .map(|header| {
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

#[cfg(all(test, target_os = "linux", target_arch = "x86_64"))]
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
        assert_eq!(
            runs,
            [(start, start + page), (start + 2 * page, start + 3 * page)]
        );
    }

    /// Maps `length` bytes of a new file, filled with ones, read-write and private: the path of
    /// the file and the mapping's address.
    fn map_test_file(length: usize) -> (std::path::PathBuf, usize) {
        use std::io::Write;
        use std::os::fd::AsRawFd;
        let path =
            std::env::temp_dir().join(format!("quench-file-page-runs-{}", std::process::id()));
        std::fs::File::create(&path)
            .and_then(|mut file| file.write_all(&vec![1; length]))
            .unwrap();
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
