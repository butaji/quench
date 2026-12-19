//! Exact 4 KiB demand-paging for main-image `.text` and `.quench.stencils_ro` when
//! `userfaultfd` write protection is absent.
//!
//! Marking cold executable pages and user-space-only stencil data `PROT_NONE` forces a
//! `SIGSEGV(SEGV_ACCERR)` per untouched 4 KiB page. The handler restores `PROT_READ | PROT_EXEC`
//! (or `PROT_READ` for stencils) on that single page via a raw syscall, so Linux
//! `do_fault_around()` clamps to the single-page VMA boundary.

use super::relro::{PAGEMAP_ENTRY_BYTES, PAGEMAP_PRESENT};
use std::cell::UnsafeCell;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

const SYS_MPROTECT: usize = 10;
const SYS_MADVISE: usize = 28;
const MADV_DONTNEED_ADVICE: usize = libc::MADV_DONTNEED as usize;
const SEGV_ACCERR: libc::c_int = 2;
const SI_ADDR_OFFSET_WORDS: usize = 2;
const PROT_NONE_MASK: usize = 0;
const PROT_READ_MASK: usize = libc::PROT_READ as usize;
const PROT_RX_MASK: usize = (libc::PROT_READ | libc::PROT_EXEC) as usize;
const DEFAULT_PAGE_BYTES: usize = 4096;
const STARTUP_UNPROTECT_PAGES: usize = 8;
const PAGEMAP_CSTR: *const libc::c_char = c"/proc/self/pagemap".as_ptr();
const PAGEMAP_CHUNK_PAGES: usize = 512;
const MIN_UNMAPPED_RUN_PAGES: usize = 4;
const VG_USERREQ_RUNNING_ON_VALGRIND: u64 = 0x1001;

struct PreviousSegv(UnsafeCell<libc::sigaction>);
// SAFETY: written strictly before `demand_text_sigaction` is installed and `PROTECT_START` is
// published with `Ordering::Release`; read-only afterward.
unsafe impl Sync for PreviousSegv {}

static PROTECT_START: AtomicUsize = AtomicUsize::new(0);
static PROTECT_END: AtomicUsize = AtomicUsize::new(0);
static STENCILS_START: AtomicUsize = AtomicUsize::new(0);
static STENCILS_END: AtomicUsize = AtomicUsize::new(0);
static STENCILS_TOUCHED: AtomicBool = AtomicBool::new(false);
static EXEMPT_TAIL_START: AtomicUsize = AtomicUsize::new(0);
static PAGE_SIZE: AtomicUsize = AtomicUsize::new(DEFAULT_PAGE_BYTES);
static UNPROTECT_BYTES: AtomicUsize = AtomicUsize::new(DEFAULT_PAGE_BYTES);
static PREVIOUS_SEGV: PreviousSegv =
    PreviousSegv(UnsafeCell::new(unsafe { std::mem::zeroed() }));

/// Start address of the demand-paged `.quench.stencils_ro` range, or 0 when inactive.
pub fn stencils_ro_start() -> usize {
    STENCILS_START.load(Ordering::Acquire)
}

#[unsafe(link_section = ".text.quench_demand_pf")]
#[inline(never)]
unsafe fn raw_mprotect(addr: usize, len: usize, prot: usize) -> isize {
    let ret: isize;
    // SAFETY: invokes Linux x86_64 `mprotect(addr, len, prot)` without touching libc or the stack.
    unsafe {
        core::arch::asm!(
            "syscall",
            inlateout("rax") SYS_MPROTECT => ret,
            in("rdi") addr,
            in("rsi") len,
            in("rdx") prot,
            lateout("rcx") _,
            lateout("r11") _,
            options(nostack, preserves_flags),
        );
    }
    ret
}

#[unsafe(link_section = ".text.quench_demand_pf")]
#[inline(never)]
unsafe fn raw_madvise(addr: usize, len: usize, advice: usize) -> isize {
    let ret: isize;
    // SAFETY: invokes Linux x86_64 `madvise(addr, len, advice)` without touching libc or the stack.
    unsafe {
        core::arch::asm!(
            "syscall",
            inlateout("rax") SYS_MADVISE => ret,
            in("rdi") addr,
            in("rsi") len,
            in("rdx") advice,
            lateout("rcx") _,
            lateout("r11") _,
            options(nostack, preserves_flags),
        );
    }
    ret
}

/// Restores access for the active `.text` bucket (`32 KiB` during startup, `4 KiB` after
/// `EntryCompiled`) or a single 4 KiB page inside `.quench.stencils_ro`.
///
/// # Safety
/// Must be called only with a valid kernel-supplied `siginfo_t` pointer (or null). Performs no
/// libc, allocator, or stack-overflow-prone calls so it can run safely while `.text` is `PROT_NONE`.
#[unsafe(link_section = ".text.quench_demand_pf")]
#[inline(never)]
pub unsafe fn try_demand_unprotect(info: *const libc::siginfo_t) -> bool {
    // SAFETY: caller guarantees `info` points to a kernel-supplied `siginfo_t` (or null).
    if info.is_null() || unsafe { (*info).si_code } != SEGV_ACCERR {
        return false;
    }
    // SAFETY: on Linux x86_64 `siginfo_t.si_addr` sits at byte offset 16 (2 `usize` words).
    let addr = unsafe { info.cast::<usize>().add(SI_ADDR_OFFSET_WORDS).read() };
    let page = PAGE_SIZE.load(Ordering::Relaxed);
    let aligned = addr & !(page - 1);
    let p_start = PROTECT_START.load(Ordering::Acquire);
    let p_end = PROTECT_END.load(Ordering::Relaxed);
    if p_start != 0 && addr >= p_start && addr < p_end {
        let chunk = UNPROTECT_BYTES.load(Ordering::Relaxed);
        let bucket_lo = addr & !(chunk - 1);
        let lo = bucket_lo.max(p_start);
        let hi = (bucket_lo + chunk).min(p_end);
        // SAFETY: `[lo, hi)` lies inside the executable load `[p_start, p_end)`.
        return unsafe { raw_mprotect(lo, hi - lo, PROT_RX_MASK) == 0 };
    }
    let s_start = STENCILS_START.load(Ordering::Acquire);
    let s_end = STENCILS_END.load(Ordering::Relaxed);
    if s_start != 0 && addr >= s_start && addr < s_end {
        STENCILS_TOUCHED.store(true, Ordering::Release);
        // SAFETY: `[aligned, aligned + page)` lies inside read-only `.quench.stencils_ro`.
        return unsafe { raw_mprotect(aligned, page, PROT_READ_MASK) == 0 };
    }
    false
}

/// Permanently exempts a trailing executable range (`.quench.libc_cold`) from `PROT_NONE` so
/// threads and spawned children running with `SIGSEGV` masked can never fault inside `libc.a`.
#[unsafe(link_section = ".text.quench_demand_pf")]
#[inline(never)]
pub fn exempt_text_tail(start: usize, end: usize) {
    let page = PAGE_SIZE.load(Ordering::Relaxed);
    let aligned_start = start & !(page - 1);
    let aligned_end = end.next_multiple_of(page);
    if aligned_start >= aligned_end {
        return;
    }
    let mut current = EXEMPT_TAIL_START.load(Ordering::Acquire);
    while current == 0 || aligned_start < current {
        match EXEMPT_TAIL_START.compare_exchange_weak(
            current,
            aligned_start,
            Ordering::Release,
            Ordering::Acquire,
        ) {
            Ok(_) => break,
            Err(observed) => current = observed,
        }
    }
    if PROTECT_START.load(Ordering::Acquire) != 0 {
        // SAFETY: caller supplies the bounds of `.quench.libc_cold` inside the executable load.
        unsafe {
            let _ = raw_mprotect(aligned_start, aligned_end - aligned_start, PROT_RX_MASK);
        }
    }
}

#[unsafe(link_section = ".text.quench_demand_pf")]
#[inline(never)]
extern "C" fn demand_text_sigaction(
    signal: libc::c_int,
    info: *mut libc::siginfo_t,
    context: *mut libc::c_void,
) {
    // SAFETY: `info` is supplied by the kernel SA_SIGINFO signal ABI.
    if unsafe { try_demand_unprotect(info) } {
        return;
    }
    // SAFETY: `PREVIOUS_SEGV` was initialized before installing this handler.
    let prev = unsafe { &*PREVIOUS_SEGV.0.get() };
    forward_previous(signal, info, context, prev);
}

#[unsafe(link_section = ".text.quench_demand_pf")]
#[inline(never)]
fn forward_previous(
    signal: libc::c_int,
    info: *mut libc::siginfo_t,
    context: *mut libc::c_void,
    previous: &libc::sigaction,
) {
    // SAFETY: forwards the exact POSIX signal ABI to the saved predecessor disposition.
    unsafe {
        match previous.sa_sigaction {
            libc::SIG_IGN => {}
            libc::SIG_DFL => {
                libc::sigaction(signal, previous, std::ptr::null_mut());
                libc::raise(signal);
            }
            handler if previous.sa_flags & libc::SA_SIGINFO != 0 => {
                std::mem::transmute::<
                    usize,
                    extern "C" fn(libc::c_int, *mut libc::siginfo_t, *mut libc::c_void),
                >(handler)(signal, info, context);
            }
            handler => {
                std::mem::transmute::<usize, extern "C" fn(libc::c_int)>(handler)(signal);
            }
        }
    }
}

/// Discards clean text pages and re-arms any overlap with `[PROTECT_START, PROTECT_END)` so the
/// next instruction fetch faults in a single 4 KiB page rather than a large folio.
#[unsafe(link_section = ".text.quench_demand_pf")]
#[inline(never)]
pub(super) fn discard_and_rearm_text(start: usize, end: usize) {
    // SAFETY: clean file-backed executable pages; re-executing refetches identical bytes.
    unsafe {
        let _ = raw_madvise(start, end - start, MADV_DONTNEED_ADVICE);
    }
    let p_start = PROTECT_START.load(Ordering::Acquire);
    let mut p_end = PROTECT_END.load(Ordering::Relaxed);
    if p_start == 0 {
        return;
    }
    UNPROTECT_BYTES.store(PAGE_SIZE.load(Ordering::Relaxed), Ordering::Release);
    let exempt = EXEMPT_TAIL_START.load(Ordering::Acquire);
    if exempt != 0 {
        p_end = p_end.min(exempt);
    }
    let ov_start = start.max(p_start);
    let ov_end = end.min(p_end);
    if ov_start < ov_end {
        // SAFETY: overlap lies inside the already-armed executable range.
        unsafe {
            let _ = raw_mprotect(ov_start, ov_end - ov_start, PROT_NONE_MASK);
        }
    }
}

/// Discards clean read-only pages and re-arms any overlap with `.quench.stencils_ro`.
#[unsafe(link_section = ".text.quench_demand_pf")]
#[inline(never)]
pub(super) fn discard_and_rearm_rodata(start: usize, end: usize) {
    // SAFETY: clean file-backed read-only pages; subsequent reads refetch identical bytes.
    unsafe {
        let _ = raw_madvise(start, end - start, MADV_DONTNEED_ADVICE);
    }
    let s_start = STENCILS_START.load(Ordering::Acquire);
    let s_end = STENCILS_END.load(Ordering::Relaxed);
    if s_start == 0 || !STENCILS_TOUCHED.load(Ordering::Acquire) {
        return;
    }
    let ov_start = start.max(s_start);
    let ov_end = end.min(s_end);
    if ov_start < ov_end {
        // SAFETY: overlap lies inside read-only `.quench.stencils_ro`.
        unsafe {
            let _ = raw_mprotect(ov_start, ov_end - ov_start, PROT_NONE_MASK);
        }
        if ov_start <= s_start && ov_end >= s_end {
            STENCILS_TOUCHED.store(false, Ordering::Release);
        }
    }
}

#[unsafe(link_section = ".text.quench_demand_pf")]
#[inline(never)]
fn startup_exempt_end(page: usize) -> usize {
    (super::super::resident_pages::quench_pages_registered as *const () as usize)
        .next_multiple_of(page)
}

#[unsafe(link_section = ".text.quench_demand_pf")]
#[inline(never)]
fn effective_protect_end(seg_end: usize) -> usize {
    let exempt_tail = EXEMPT_TAIL_START.load(Ordering::Acquire);
    if exempt_tail != 0 { seg_end.min(exempt_tail) } else { seg_end }
}

#[unsafe(link_section = ".text.quench_demand_pf")]
#[inline(never)]
fn running_on_valgrind() -> bool {
    let args: [u64; 6] = [VG_USERREQ_RUNNING_ON_VALGRIND, 0, 0, 0, 0, 0];
    let mut res: u64 = 0;
    // SAFETY: Valgrind's x86_64 client-request no-op sequence; leaves `rdi`/`rbx` unchanged.
    unsafe {
        core::arch::asm!(
            "rol rdi, 3",
            "rol rdi, 13",
            "rol rdi, 61",
            "rol rdi, 51",
            "xchg rbx, rbx",
            in("rax") args.as_ptr(),
            inout("rdx") res,
            options(nostack),
        );
    }
    res != 0
}

fn handlers_below_protect(seg_start: usize, exempt_start: usize) -> bool {
    let handlers = [
        try_demand_unprotect as *const () as usize,
        exempt_text_tail as *const () as usize,
        demand_text_sigaction as *const () as usize,
        forward_previous as *const () as usize,
        discard_and_rearm_text as *const () as usize,
        discard_and_rearm_rodata as *const () as usize,
        raw_mprotect as *const () as usize,
        raw_madvise as *const () as usize,
        startup_exempt_end as *const () as usize,
        effective_protect_end as *const () as usize,
        flush_unmapped_run as *const () as usize,
        protect_unmapped_runs as *const () as usize,
        running_on_valgrind as *const () as usize,
        arm_stencils as *const () as usize,
        arm_at_begin_main as *const () as usize,
        arm_at_entry_compiled as *const () as usize,
    ];
    handlers.into_iter().all(|addr| addr >= seg_start && addr < exempt_start)
}

fn install_demand_handler() -> bool {
    // SAFETY: called once after Rust's stack-overflow handler is installed and before arming.
    unsafe {
        let mut previous: libc::sigaction = std::mem::zeroed();
        if libc::sigaction(libc::SIGSEGV, std::ptr::null(), &mut previous) != 0 {
            return false;
        }
        PREVIOUS_SEGV.0.get().write(previous);
        let mut action: libc::sigaction = std::mem::zeroed();
        action.sa_sigaction = demand_text_sigaction as *const () as usize;
        action.sa_flags =
            libc::SA_SIGINFO | libc::SA_NODEFER | (previous.sa_flags & libc::SA_ONSTACK);
        libc::sigemptyset(&mut action.sa_mask);
        libc::sigaction(libc::SIGSEGV, &action, std::ptr::null_mut()) == 0
    }
}

#[unsafe(link_section = ".text.quench_demand_pf")]
#[inline(never)]
fn arm_stencils(stencils_start: usize, stencils_end: usize, page: usize) {
    let start = stencils_start.next_multiple_of(page);
    let end = stencils_end & !(page - 1);
    if stencils_start == 0 || start >= end {
        return;
    }
    STENCILS_END.store(end, Ordering::Relaxed);
    STENCILS_START.store(start, Ordering::Release);
    // SAFETY: `.quench.stencils_ro` contains only user-space JIT templates, never syscall buffers.
    unsafe {
        let _ = raw_madvise(start, end - start, MADV_DONTNEED_ADVICE);
        if raw_mprotect(start, end - start, PROT_NONE_MASK) != 0 {
            STENCILS_START.store(0, Ordering::Release);
        }
    }
}

/// Arms exact 4 KiB demand paging right after `begin_main()` so CLI, Lua, Wasm, and Realm boot
/// avoid 64 KiB fault-around on cold `.text` and `.quench.stencils_ro`.
#[unsafe(link_section = ".text.quench_demand_pf")]
#[inline(never)]
pub fn arm_at_begin_main(stencils_start: usize, stencils_end: usize) {
    if super::registration_active()
        || PROTECT_START.load(Ordering::Relaxed) != 0
        || running_on_valgrind()
    {
        return;
    }
    let page = super::page_size();
    let Some((seg_start, seg_end)) = super::main_load_segment(page, libc::PF_X, libc::PF_X, true)
    else {
        return;
    };
    let exempt_start = startup_exempt_end(page).max(seg_start);
    let protect_end = effective_protect_end(seg_end);
    if exempt_start >= protect_end
        || !handlers_below_protect(seg_start, exempt_start)
        || !install_demand_handler()
    {
        return;
    }
    PAGE_SIZE.store(page, Ordering::Relaxed);
    UNPROTECT_BYTES.store(page * STARTUP_UNPROTECT_PAGES, Ordering::Release);
    PROTECT_END.store(protect_end, Ordering::Relaxed);
    PROTECT_START.store(exempt_start, Ordering::Release);
    arm_stencils(stencils_start, stencils_end, page);
    let len = protect_end - exempt_start;
    // SAFETY: handlers lie strictly below `exempt_start`; pre-discard to avoid `---p` zombies.
    unsafe {
        let _ = raw_madvise(exempt_start, len, MADV_DONTNEED_ADVICE);
        if raw_mprotect(exempt_start, len, PROT_NONE_MASK) != 0 {
            PROTECT_START.store(0, Ordering::Release);
        }
    }
}

#[unsafe(link_section = ".text.quench_demand_pf")]
#[inline(never)]
fn flush_unmapped_run(run_start: &mut usize, run_pages: &mut usize, page: usize) {
    if *run_pages >= MIN_UNMAPPED_RUN_PAGES {
        // SAFETY: `[run_start, run_start + run_pages * page)` lies inside the executable load.
        unsafe {
            let _ = raw_mprotect(*run_start, *run_pages * page, PROT_NONE_MASK);
        }
    }
    *run_start = 0;
    *run_pages = 0;
}

#[unsafe(link_section = ".text.quench_demand_pf")]
#[inline(never)]
fn protect_unmapped_runs(start: usize, end: usize, page: usize) {
    // SAFETY: opens read-only procfs pagemap with CLOEXEC.
    let fd = unsafe { libc::open(PAGEMAP_CSTR, libc::O_RDONLY | libc::O_CLOEXEC) };
    if fd < 0 {
        return;
    }
    let mut entries = [0u64; PAGEMAP_CHUNK_PAGES];
    let (mut run_start, mut run_pages) = (0usize, 0usize);
    let mut chunk_addr = start;
    while chunk_addr < end {
        let count = ((end - chunk_addr) / page).min(PAGEMAP_CHUNK_PAGES);
        let bytes = count * PAGEMAP_ENTRY_BYTES;
        let offset = (chunk_addr / page * PAGEMAP_ENTRY_BYTES) as libc::off_t;
        // SAFETY: `entries` holds `count` `u64` words.
        let read = unsafe { libc::pread(fd, entries.as_mut_ptr().cast(), bytes, offset) };
        if read != bytes as isize {
            break;
        }
        for (idx, &entry) in entries[..count].iter().enumerate() {
            if entry & PAGEMAP_PRESENT == 0 {
                if run_pages == 0 {
                    run_start = chunk_addr + idx * page;
                }
                run_pages += 1;
            } else {
                flush_unmapped_run(&mut run_start, &mut run_pages, page);
            }
        }
        chunk_addr += count * page;
    }
    flush_unmapped_run(&mut run_start, &mut run_pages, page);
    // SAFETY: closes the descriptor opened above.
    unsafe {
        libc::close(fd);
    }
}

/// Fallback arming at `EntryCompiled` for embedders that did not call `arm_at_begin_main`.
#[unsafe(link_section = ".text.quench_demand_pf")]
#[inline(never)]
pub fn arm_at_entry_compiled(run_end: usize) {
    UNPROTECT_BYTES.store(PAGE_SIZE.load(Ordering::Relaxed), Ordering::Release);
    if super::registration_active()
        || PROTECT_START.load(Ordering::Relaxed) != 0
        || running_on_valgrind()
    {
        return;
    }
    let page = super::page_size();
    let Some((seg_start, seg_end)) = super::main_load_segment(page, libc::PF_X, libc::PF_X, true)
    else {
        return;
    };
    let exempt_start = startup_exempt_end(page).max(seg_start);
    let protect_end = effective_protect_end(seg_end);
    let run_end_aligned = run_end.next_multiple_of(page).clamp(exempt_start, protect_end);
    if exempt_start >= protect_end
        || !handlers_below_protect(seg_start, exempt_start)
        || !install_demand_handler()
    {
        return;
    }
    PAGE_SIZE.store(page, Ordering::Relaxed);
    PROTECT_END.store(protect_end, Ordering::Relaxed);
    PROTECT_START.store(exempt_start, Ordering::Release);
    if run_end_aligned < protect_end {
        let tail_len = protect_end - run_end_aligned;
        // SAFETY: handlers sit strictly below `exempt_start`; discard tail pages first.
        unsafe {
            let _ = raw_madvise(run_end_aligned, tail_len, MADV_DONTNEED_ADVICE);
            if raw_mprotect(run_end_aligned, tail_len, PROT_NONE_MASK) != 0 {
                PROTECT_START.store(0, Ordering::Release);
                return;
            }
        }
    }
    protect_unmapped_runs(exempt_start, run_end_aligned, page);
}
