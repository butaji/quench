//! The code every run's start executes, which the link order packs into one block between two
//! marks (`link/x86_64-linux.order`, `tools/link-order.sh`), and how a run maps it.
//!
//! The CLI's link places the block at the start of a code segment aligned to `HUGE_PAGE_BYTES`
//! (`build.rs`, `align_code_to_huge_pages`), so the whole block lies in one huge page. When the
//! page cache holds that range as one huge folio, the start maps it with one fault and one
//! page-table entry instead of 424 small pages (P0 hello, x86_64, experiment build, 2026-11-29,
//! wall q25 of 400 runs: default 3.13 -> 2.94 ms, no-JIT 3.07 -> 2.94 ms, `--version` 1.47 ->
//! 1.34 ms; peak RSS +0.1-0.3 MB on P0-P2, P6 and richards, the huge page's untouched rest). A cache that holds it in small folios, as
//! the linker's own write leaves it, maps it as before; the startup image's builder refills it
//! (`refill_cache`).

use super::process_start::StartSpan;

/// The first function of the code every run's start executes, which the link order places
/// together, ahead of `quench_start_text_end`.
#[unsafe(no_mangle)]
#[inline(never)]
pub extern "C" fn quench_start_text_begin() -> u32 {
    std::hint::black_box(1)
}

/// The value `quench_start_text_end` returns.
const START_TEXT_END_MARK: u32 = 2;
/// The radix of the hexadecimal addresses and offsets in `/proc/self/maps`.
pub(crate) const MAPS_RADIX: u32 = 16;

/// The function the link order places right after the start's code.
#[unsafe(no_mangle)]
#[inline(never)]
pub extern "C" fn quench_start_text_end() -> u32 {
    std::hint::black_box(START_TEXT_END_MARK)
}

/// The value `quench_interpreter_start_text_begin` returns.
const INTERPRETER_START_TEXT_BEGIN_MARK: u32 = 5;
/// The value `quench_lua_start_text_begin` returns.
const LUA_START_TEXT_BEGIN_MARK: u32 = 3;
/// The value `quench_lua_start_text_end` returns.
const LUA_START_TEXT_END_MARK: u32 = 4;

/// The first function of the code a JavaScript start executes without the JIT: the link order
/// places the code only the JIT's start executes ahead of it in the block.
#[unsafe(no_mangle)]
#[inline(never)]
pub extern "C" fn quench_interpreter_start_text_begin() -> u32 {
    std::hint::black_box(INTERPRETER_START_TEXT_BEGIN_MARK)
}

/// The first function of the code a Lua start executes. The link order places what it shares
/// with the JavaScript start from here to `quench_start_text_end`, then what only a Lua start
/// executes, up to `quench_lua_start_text_end`: one span, which `populate_lua` maps.
#[unsafe(no_mangle)]
#[inline(never)]
pub extern "C" fn quench_lua_start_text_begin() -> u32 {
    std::hint::black_box(LUA_START_TEXT_BEGIN_MARK)
}

/// The function the link order places right after the Lua start's code.
#[unsafe(no_mangle)]
#[inline(never)]
pub extern "C" fn quench_lua_start_text_end() -> u32 {
    std::hint::black_box(LUA_START_TEXT_END_MARK)
}

/// `madvise`'s populate-for-reading advice (Linux 5.14): maps every page of a range at once.
const MADV_POPULATE_READ: libc::c_int = 22;
/// The most start code `populate` maps: a link without the start's order places the two marks
/// anywhere.
const START_TEXT_MOST_BYTES: usize = 8 << 20;
/// The span one second-level page-table entry maps on x86_64.
pub const HUGE_PAGE_BYTES: usize = 2 << 20;

unsafe extern "C" {
    /// The end of the executable's code, which the linker defines.
    static etext: u8;
}

/// The bounds between two marks, when the link placed them in order and close together.
fn span(begin: extern "C" fn() -> u32, end: extern "C" fn() -> u32) -> Option<(usize, usize)> {
    let (begin, end) = (begin as *const () as usize, end as *const () as usize);
    (begin < end && end - begin <= START_TEXT_MOST_BYTES).then_some((begin, end))
}

/// The two marks around a start's span.
fn marks(start: StartSpan) -> (extern "C" fn() -> u32, extern "C" fn() -> u32) {
    match start {
        StartSpan::JavaScript => (quench_start_text_begin, quench_start_text_end),
        StartSpan::JavaScriptInterpreter => {
            (quench_interpreter_start_text_begin, quench_start_text_end)
        }
        StartSpan::Lua => (quench_lua_start_text_begin, quench_lua_start_text_end),
    }
}

/// The block's bounds.
fn block() -> Option<(usize, usize)> {
    span(quench_start_text_begin, quench_start_text_end)
}

/// The huge pages that hold the block, when the link aligned it to one (an image's link and a
/// link without the CLI's alignment do not).
fn huge_span((begin, end): (usize, usize)) -> Option<(usize, usize)> {
    (begin % HUGE_PAGE_BYTES == 0).then(|| (begin, end.next_multiple_of(HUGE_PAGE_BYTES)))
}

/// Maps the start's code in one call. With `map_touched_pages_only` each code page the start
/// touches faults alone, and the start touches the run of pages the link order packed it into;
/// one populate maps them all for a fraction of what their faults cost. An aligned block may
/// map as huge pages; the code after it may not, so the cache's larger folios there still map
/// only the pages a run touches.
pub fn populate(start: StartSpan) {
    let Some((begin, end)) = span_of(start) else {
        return;
    };
    if let Some((huge_begin, huge_end)) = huge_span((begin, end)) {
        let code_end =
            (&raw const etext as usize).next_multiple_of(super::resident_pages::page_size());
        // SAFETY: advice on this executable's own code mapping, which changes how it maps, never
        // what it reads.
        unsafe {
            libc::madvise(
                huge_begin as *mut libc::c_void,
                huge_end - huge_begin,
                libc::MADV_HUGEPAGE,
            );
            if code_end > huge_end {
                libc::madvise(
                    huge_end as *mut libc::c_void,
                    code_end - huge_end,
                    libc::MADV_NOHUGEPAGE,
                );
            }
        }
    }
    populate_span((begin, end));
}

/// The bounds of a start's span.
fn span_of(start: StartSpan) -> Option<(usize, usize)> {
    let (begin, end) = marks(start);
    span(begin, end)
}

/// Maps every page of the code between `begin` and `end`.
fn populate_span((begin, end): (usize, usize)) {
    let start = begin - begin % super::resident_pages::page_size();
    // SAFETY: advice on this executable's own code mapping, which changes how it maps, never
    // what it reads.
    unsafe {
        libc::madvise(start as *mut libc::c_void, end - start, MADV_POPULATE_READ);
    }
}

/// Reclaims the block's cached small folios and maps it again, so that the cache reads it back
/// as huge folios, which every later start maps whole. Only the startup image's builder runs it,
/// once per image, from outside the block (`#[cold]` code the link order does not place in it):
/// a folio another process maps stays as it is, and its start maps it as before.
#[cold]
#[inline(never)]
pub fn refill_cache() {
    let Some(span) = block() else { return };
    let Some((huge_begin, huge_end)) = huge_span(span) else {
        return;
    };
    let (Ok(executable), Some(offset)) = (
        std::fs::File::open("/proc/self/exe"),
        file_offset(huge_begin),
    ) else {
        return;
    };
    let length = huge_end - huge_begin;
    // SAFETY: advice on this executable's own code mapping and file; the next touch of a
    // reclaimed page reads the same bytes back.
    unsafe {
        // Unmaps the block from this process; the cache drops each folio no other process maps.
        libc::madvise(huge_begin as *mut libc::c_void, length, libc::MADV_PAGEOUT);
        libc::posix_fadvise(
            std::os::fd::AsRawFd::as_raw_fd(&executable),
            offset,
            length as libc::off_t,
            libc::POSIX_FADV_DONTNEED,
        );
        libc::madvise(huge_begin as *mut libc::c_void, length, MADV_POPULATE_READ);
    }
}

/// The executable file's offset that `address` maps, from the process's own mapping table.
fn file_offset(address: usize) -> Option<libc::off_t> {
    let maps = std::fs::read_to_string("/proc/self/maps").ok()?;
    maps.lines().find_map(|line| {
        let mut fields = line.split_whitespace();
        let (start, end) = fields.next()?.split_once('-')?;
        let (start, end) = (
            usize::from_str_radix(start, MAPS_RADIX).ok()?,
            usize::from_str_radix(end, MAPS_RADIX).ok()?,
        );
        let offset = usize::from_str_radix(fields.nth(1)?, MAPS_RADIX).ok()?;
        (start..end)
            .contains(&address)
            .then(|| (offset + address - start) as libc::off_t)
    })
}
