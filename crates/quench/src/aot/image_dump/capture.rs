//! The capture side of a dump: the saved run's runtime is written out from the dumping process
//! (`write`), and `begin` starts the arena that holds it.

use super::*;
use crate::host::start_text::MAPS_RADIX;
use quench_alloc::GRANULE_BYTES;

/// The arena's reserved span, which the mappings of the dumping process are checked against.
const DUMP_ARENA_SPAN: u64 = 1 << 34;
/// The status a dump that could not be written, or whose arena was taken, exits with.
const DUMP_FAILURE_STATUS: i32 = 2;
/// The bytes of one page-table entry in `/proc/self/pagemap`.
const PAGEMAP_ENTRY_BYTES: usize = 8;
/// The bits of a page-table entry that say a page is present or swapped out.
const PRESENT_OR_SWAPPED: u64 = 3 << 62;
/// The granules one word of `quench_alloc::freed_granules` marks.
const GRANULE_BITS: usize = 64;

/// The anonymous mappings that held before the dump began (`begin`), which it leaves out.
static BEFORE: std::sync::Mutex<Vec<(u64, u64)>> = std::sync::Mutex::new(Vec::new());

/// Starts the dump `DUMP_VARIABLE` asks for: from here every allocation is the arena's. Call
/// first in `main`.
pub fn begin() {
    if requested_wait().is_none() {
        return;
    }
    // Read before the arena serves allocations, so the dump holds no copy of it.
    let before = maps()
        .into_iter()
        .filter(|mapping| mapping.anonymous())
        .map(|mapping| (mapping.start, mapping.end))
        .collect();
    *BEFORE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = before;
    if !quench_alloc::begin_dump() {
        eprintln!("quench: image dump: the arena's range is taken");
        std::process::exit(DUMP_FAILURE_STATUS);
    }
}

/// One line of `/proc/self/maps`.
struct Mapping {
    start: u64,
    end: u64,
    protection: u64,
    name: String,
    inode: u64,
}

impl Mapping {
    fn anonymous(&self) -> bool {
        self.inode == 0 && self.name.is_empty()
    }
}

fn maps() -> Vec<Mapping> {
    let text = std::fs::read_to_string("/proc/self/maps").unwrap_or_default();
    text.lines()
        .filter_map(|line| {
            let mut fields = line.split_ascii_whitespace();
            let (start, end) = fields.next()?.split_once('-')?;
            let permissions = fields.next()?.as_bytes();
            let _offset = fields.next()?;
            let _device = fields.next()?;
            let inode = fields.next()?.parse().ok()?;
            let name = fields.collect::<Vec<_>>().join(" ");
            let mut protection = 0;
            for (flag, bit) in [
                (b'r', libc::PROT_READ),
                (b'w', libc::PROT_WRITE),
                (b'x', libc::PROT_EXEC),
            ] {
                if permissions.contains(&flag) {
                    protection |= bit as u64;
                }
            }
            Some(Mapping {
                start: u64::from_str_radix(start, MAPS_RADIX).ok()?,
                end: u64::from_str_radix(end, MAPS_RADIX).ok()?,
                protection,
                name,
                inode,
            })
        })
        .collect()
}

/// The resident pages of `[start, end)` as runs of whole pages (`/proc/self/pagemap`).
fn resident_runs(start: u64, end: u64) -> Vec<(u64, u64)> {
    let Ok(pagemap) = File::open("/proc/self/pagemap") else {
        return vec![(start, end)];
    };
    let pages = ((end - start) / PAGE as u64) as usize;
    let mut entries = vec![0u8; pages * PAGEMAP_ENTRY_BYTES];
    if pagemap
        .read_exact_at(
            &mut entries,
            start / PAGE as u64 * PAGEMAP_ENTRY_BYTES as u64,
        )
        .is_err()
    {
        return vec![(start, end)];
    }
    let mut runs: Vec<(u64, u64)> = Vec::new();
    for (index, entry) in entries
        .as_chunks::<PAGEMAP_ENTRY_BYTES>()
        .0
        .iter()
        .enumerate()
    {
        let entry = u64::from_le_bytes(*entry);
        // Present or swapped.
        if entry & PRESENT_OR_SWAPPED == 0 {
            continue;
        }
        let page = start + (index * PAGE) as u64;
        match runs.last_mut() {
            Some(run) if run.1 == page => run.1 = page + PAGE as u64,
            _ => runs.push((page, page + PAGE as u64)),
        }
    }
    runs
}

/// The executable's thread-local block (offset below the thread pointer, length) and its
/// writable segments, from its program headers.
fn image_layout() -> (u64, Vec<(u64, u64)>) {
    let mut found = PhdrScan {
        tls: 0,
        writable: Vec::new(),
        seen: false,
    };
    // SAFETY: `scan_phdr` reads only what it is passed.
    unsafe { libc::dl_iterate_phdr(Some(scan_phdr), (&raw mut found).cast()) };
    (found.tls, found.writable)
}

/// The accumulator `scan_phdr` fills in for the first object `dl_iterate_phdr` visits.
struct PhdrScan {
    tls: u64,
    writable: Vec<(u64, u64)>,
    seen: bool,
}

unsafe extern "C" fn scan_phdr(
    info: *mut libc::dl_phdr_info,
    _: libc::size_t,
    data: *mut libc::c_void,
) -> libc::c_int {
    // SAFETY: `dl_iterate_phdr` passes valid headers and `image_layout`'s `PhdrScan`.
    unsafe {
        let found = &mut *data.cast::<PhdrScan>();
        if found.seen {
            return 1;
        }
        found.seen = true;
        let info = &*info;
        for index in 0..info.dlpi_phnum as usize {
            let header = &*info.dlpi_phdr.add(index);
            if header.p_type == libc::PT_TLS {
                let align = header.p_align.max(1);
                found.tls = header.p_memsz.next_multiple_of(align);
            } else if header.p_type == libc::PT_LOAD && header.p_flags & libc::PF_W != 0 {
                let start = info.dlpi_addr + header.p_vaddr;
                found.writable.push((start, start + header.p_memsz));
            }
        }
        1
    }
}

/// The calling thread's thread pointer.
pub(super) fn thread_pointer() -> u64 {
    let pointer: u64;
    // SAFETY: the C library keeps the thread control block's own address at its start.
    #[cfg(target_arch = "x86_64")]
    unsafe {
        std::arch::asm!("mov {}, fs:0", out(reg) pointer, options(nostack, readonly, preserves_flags))
    };
    #[cfg(not(target_arch = "x86_64"))]
    {
        pointer = 0;
    }
    pointer
}

/// Adds `[start, end)`'s pages to `runs`, leaving out what the run freed of the arena
/// (`quench_alloc::freed_granules`, as zeros) and every page left all zero, which the
/// region's fresh mapping reads as zero anyway.
fn push_pages(runs: &mut Vec<(u64, Vec<u8>, bool)>, start: u64, end: u64, mapped: bool) {
    let mut page = start;
    while page < end {
        let mut bytes = bytes_at(page, page + PAGE as u64);
        let freed = quench_alloc::freed_granules(page as usize);
        for (index, granule) in bytes
            .as_chunks_mut::<GRANULE_BYTES>()
            .0
            .iter_mut()
            .enumerate()
        {
            if freed[index / GRANULE_BITS] >> (index % GRANULE_BITS) & 1 != 0 {
                granule.fill(0);
            }
        }
        if bytes.iter().any(|&byte| byte != 0) {
            match runs.last_mut() {
                Some((at, run, kind)) if *kind == mapped && *at + run.len() as u64 == page => {
                    run.extend_from_slice(&bytes)
                }
                _ => runs.push((page, bytes, mapped)),
            }
        }
        page += PAGE as u64;
    }
}

fn bytes_at(start: u64, end: u64) -> Vec<u8> {
    // SAFETY: the caller names memory this process maps readable.
    unsafe { std::slice::from_raw_parts(start as *const u8, (end - start) as usize) }.to_vec()
}

/// Ends the dump `begin` started: `root` is the restored runtime and entry, leaked into the
/// arena. Writes the process memory they lie in to the dump's path and exits.
pub(crate) fn write(wait: usize, root: *mut u8) -> ! {
    let status = match capture(wait, root) {
        Ok(()) => 0,
        Err(error) => {
            eprintln!("quench: image dump: {error}");
            DUMP_FAILURE_STATUS
        }
    };
    // SAFETY: ends the process without running its exit handlers, whose state is the dump's.
    unsafe { libc::_exit(status) }
}

/// The dump of the run `write` ends: the arena, the mappings the dump keeps, the image's
/// writable segments and the thread-local block, as the dump's path names them.
fn capture(wait: usize, root: *mut u8) -> Result<(), String> {
    let path = dump_path()?;
    let (_, used) = quench_alloc::end_dump();
    // Read once the arena is closed, so the dump holds no copy of it.
    let mappings = maps();
    let (stack, tp) = fixed_stack_and_thread_pointer()?;
    let before = take_before();
    let (tls, writable) = image_layout();
    let mut dump = Dump {
        wait: wait as u64,
        root: root as u64,
        fixed_next: quench_alloc::fixed_space_next() as u64,
        ..Dump::default()
    };
    push_arena(&mut dump, used);
    let layout = Layout {
        stack,
        arena_end: ARENA_BASE + DUMP_ARENA_SPAN,
        before,
        table: quench_runtime::fixed_layout_table_range()
            .map(|(start, length)| (start as u64, (start + length) as u64)),
        writable: &writable,
        image: std::fs::read_link("/proc/self/exe")
            .ok()
            .map(|path| path.to_string_lossy().into_owned()),
    };
    for mapping in mappings {
        record_mapping(&mut dump, &mapping, &layout);
    }
    push_initial_values(&mut dump, tls, tp, &writable);
    std::fs::write(&path, dump.encode(0, &mut Default::default()))
        .map_err(|error| format!("{path}: {error}"))
}

/// The fixed stack's base and the thread pointer, once the reservations hold their fixed
/// addresses and the worker runs on the fixed stack.
fn fixed_stack_and_thread_pointer() -> Result<(u64, u64), String> {
    if !quench_alloc::fixed_layout_held() {
        return Err("a reservation missed its fixed address".into());
    }
    let stack = quench_alloc::FIXED_STACK_BASE as u64;
    let tp = thread_pointer();
    if !(stack..ARENA_BASE).contains(&tp) {
        return Err("the worker does not run on the fixed stack".into());
    }
    Ok((stack, tp))
}

/// The dump's path: the part of `DUMP_VARIABLE` after its first colon.
fn dump_path() -> Result<String, String> {
    std::env::var(DUMP_VARIABLE)
        .ok()
        .and_then(|value| value.split_once(':').map(|(_, path)| path.to_owned()))
        .ok_or_else(|| "no dump path".into())
}

/// The mappings that held before the dump began, taken from their record.
fn take_before() -> Vec<(u64, u64)> {
    std::mem::take(
        &mut *BEFORE
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner),
    )
}

/// Records the arena's region and its resident pages in `dump`, for `used` bytes of it; returns
/// the arena's end.
fn push_arena(dump: &mut Dump, used: usize) -> u64 {
    let arena_end = ARENA_BASE + used.next_multiple_of(PAGE) as u64;
    dump.regions.push((
        ARENA_BASE,
        arena_end - ARENA_BASE,
        (libc::PROT_READ | libc::PROT_WRITE) as u64,
    ));
    for (start, end) in resident_runs(ARENA_BASE, arena_end) {
        push_pages(&mut dump.runs, start, end, true);
    }
    arena_end
}

/// Records the thread-local block of `tls` bytes below the thread pointer `tp`, and the writable
/// segments' bytes.
fn push_initial_values(dump: &mut Dump, tls: u64, tp: u64, writable: &[(u64, u64)]) {
    dump.tls.push((tls, bytes_at(tp - tls, tp)));
    for &(start, end) in writable {
        dump.statics.push((start, bytes_at(start, end)));
    }
}

/// What a mapping of the dumping process is checked against: the worker's stack, the arena's end,
/// the mappings that held before the dump began, the fixed layout's table, the image's writable
/// segments and the executable's path.
struct Layout<'a> {
    stack: u64,
    arena_end: u64,
    before: Vec<(u64, u64)>,
    table: Option<(u64, u64)>,
    writable: &'a [(u64, u64)],
    image: Option<String>,
}

/// Records one mapping of the dumping process: a reservation's pages and region, when the run
/// keeps it, or else the process's own memory the dump must not point into (`foreign`).
fn record_mapping(dump: &mut Dump, mapping: &Mapping, layout: &Layout) {
    let kept = kept_mapping(mapping, layout);
    let in_table = layout
        .table
        .is_some_and(|(start, end)| mapping.start >= start && mapping.end <= end);
    if kept {
        dump.regions.push((
            mapping.start,
            mapping.end - mapping.start,
            mapping.protection,
        ));
    }
    if (kept || in_table) && mapping.protection & libc::PROT_READ as u64 != 0 {
        for (start, end) in resident_runs(mapping.start, mapping.end) {
            push_pages(&mut dump.runs, start, end, false);
        }
    }
    if is_foreign(mapping, layout, kept, in_table) {
        dump.foreign.push((
            mapping.start,
            mapping.end,
            if mapping.name.is_empty() {
                format!("anonymous {:#x}", mapping.start)
            } else {
                mapping.name.clone()
            },
        ));
    }
}

/// Whether the runtime keeps a mapping: an anonymous one in its reserved fixed range that is not
/// among the mappings the layout already had. The runtime's reservations; an anonymous mapping
/// elsewhere is the C library's (the standard library's own allocations of thread-local
/// destructor lists go straight to it), which a dump never carries.
fn kept_mapping(mapping: &Mapping, layout: &Layout) -> bool {
    let earlier = layout.before.contains(&(mapping.start, mapping.end));
    let fixed = quench_alloc::fixed_space_range();
    mapping.anonymous()
        && !earlier
        && (fixed.start as u64..fixed.end as u64).contains(&mapping.start)
}

/// Whether a mapping lies in the writable part of the image's own layout.
fn in_image(mapping: &Mapping, layout: &Layout) -> bool {
    layout.writable.iter().any(|&(start, end)| {
        mapping.start < end.next_multiple_of(PAGE as u64) && mapping.end > start
    })
}

/// Whether a dump carries no pages of a mapping: the process's own (its stack, heap and vdso, or
/// a file it did not load as its image) or an anonymous one no kept run, table or image claims.
fn is_foreign(mapping: &Mapping, layout: &Layout, kept: bool, in_table: bool) -> bool {
    let process = ["[stack]", "[heap]", "[vdso]", "[vvar]"].contains(&mapping.name.as_str())
        || (mapping.name.starts_with('/')
            && Some(mapping.name.as_str()) != layout.image.as_deref());
    let ours = (layout.stack..layout.arena_end).contains(&mapping.start);
    process || (mapping.anonymous() && !kept && !ours && !in_table && !in_image(mapping, layout))
}
