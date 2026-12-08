//! The support object's edge rows in this process (`memory`): the same source a residual image
//! links (`replay_support/edges.rs`, `arena.rs`, `number_text.rs`), over this process's system
//! calls, its arguments the guest's, and its arena one reserved region.
#[path = "../replay_support/arena.rs"]
mod arena;
#[path = "../replay_support/collector.rs"]
mod collector;
#[cfg(target_arch = "x86_64")]
#[path = "../replay_support/preserving.rs"]
mod preserving;
#[path = "../replay_support/edges.rs"]
mod edges;
#[path = "../../../../quench-runtime/src/staged/fdlibm_exponential.rs"]
#[allow(dead_code)]
mod fdlibm_exponential;
#[path = "../replay_support/frames.rs"]
mod frames;
/// Standard input's lines (`residual::stdin_lines`), which the edge row `quench_input_line` returns.
#[path = "../replay_support/input.rs"]
mod input;
#[path = "../../../../quench-runtime/src/line_terminators.rs"]
mod line_terminators;
/// Standard input's descriptor, which the support's input reads.
use libc::STDIN_FILENO as STANDARD_INPUT;
#[path = "../../../../quench-runtime/src/number_format.rs"]
#[allow(dead_code)]
mod number_format;
#[path = "../../../../quench-runtime/src/number_radix.rs"]
mod number_radix;
#[path = "../../../../quench-runtime/src/number_shortest.rs"]
#[allow(dead_code)] // Its layout only: the digits are the VM's (`system::shortest_digits`).
mod number_shortest;
#[path = "../replay_support/number_text.rs"]
mod number_text;
/// The matcher edge rows (`regexp`), which only this process links.
#[path = "regexp_edges.rs"]
mod regexp_edges;
#[path = "string_slice_edges.rs"]
mod string_slice_edges;
#[path = "wide_text.rs"]
mod wide_text;
/// The engine's `toFixed` and `toPrecision` texts, which the edge rows write as they are.
#[path = "../../modules/readline_rules.rs"]
mod readline_rules;
use quench_runtime::vm::jit_backend::site_layout;
/// Where a throw resumes, as the support object resumes it.
#[path = "unwind.rs"]
#[allow(dead_code)]
pub(super) mod unwind;
#[path = "../replay_support/utf8.rs"]
mod utf8;

use std::sync::OnceLock;

/// The collected heap's class of a new object of `bytes` (`collector::small_class`), whose cell a site of static size
/// takes in line (`cell_run`).
pub(super) fn allocation_class(bytes: usize) -> Option<usize> {
    collector::small_class(bytes, true)
}

/// The bytes of a cell of the collected heap's class `class` (`allocation_class`): what a site that bumps one writes.
pub(super) fn cell_bytes(class: usize) -> usize {
    collector::class_bytes(class)
}

/// The bump record a site of static size takes its cell from in line (`collector::Bump`): its symbol, and where it
/// keeps each class (`staged::bump::CellRun`).
pub(super) const BUMP_SYMBOL: &str = collector::BUMP_SYMBOL;

pub(super) fn cell_run(class: usize) -> quench_runtime::staged::bump::CellRun {
    let word = |first: usize| (first + class * std::mem::size_of::<usize>()) as i32;
    quench_runtime::staged::bump::CellRun {
        open: collector::BUMP_OPEN as i32,
        cursor: word(collector::BUMP_CURSOR),
        end: word(collector::BUMP_END),
    }
}

/// The guest's arguments after its entry (`process.argv.slice(2)`).
static ARGUMENTS: OnceLock<Vec<Vec<u8>>> = OnceLock::new();

/// Sets the arguments the edge rows read; once, before the program runs.
pub(super) fn set_arguments(arguments: &[String]) {
    let _ = ARGUMENTS.set(
        arguments
            .iter()
            .map(|argument| argument.as_bytes().to_vec())
            .collect(),
    );
}

/// The address of the edge row `name` (`lower::EDGES`).
pub(super) fn edge(name: &str) -> Option<usize> {
    let rows: [(&str, usize); 44] = [
        (
            "quench_ignore_sigpipe",
            quench_ignore_sigpipe as *const () as usize,
        ),
        (
            "quench_argument_count",
            edges::quench_argument_count as *const () as usize,
        ),
        (
            "quench_argument",
            edges::quench_argument as *const () as usize,
        ),
        (
            "quench_string_number",
            edges::quench_string_number as *const () as usize,
        ),
        (
            "quench_line_text",
            edges::quench_line_text as *const () as usize,
        ),
        (
            "quench_line_integer",
            edges::quench_line_integer as *const () as usize,
        ),
        (
            "quench_line_space",
            edges::quench_line_space as *const () as usize,
        ),
        (
            "quench_line_end",
            edges::quench_line_end as *const () as usize,
        ),
        (
            "quench_arena_allocate",
            frames::quench_arena_allocate as *const () as usize,
        ),
        (
            "quench_region_allocate",
            arena::quench_region_allocate as *const () as usize,
        ),
        (
            "quench_arena_mark",
            arena::quench_arena_mark as *const () as usize,
        ),
        (
            "quench_arena_release",
            arena::quench_arena_release as *const () as usize,
        ),
        (
            "quench_array_push",
            arena::quench_array_push as *const () as usize,
        ),
        (
            "quench_array_push_number",
            arena::quench_array_push_number as *const () as usize,
        ),
        (
            "quench_time_value",
            edges::quench_time_value as *const () as usize,
        ),
        (
            "quench_math_log",
            edges::quench_math_log as *const () as usize,
        ),
        (
            "quench_math_pow",
            edges::quench_math_pow as *const () as usize,
        ),
        (
            "quench_number_remainder",
            edges::quench_number_remainder as *const () as usize,
        ),
        (
            "quench_number_fixed",
            frames::quench_number_fixed as *const () as usize,
        ),
        (
            "quench_number_precision",
            frames::quench_number_precision as *const () as usize,
        ),
        (
            "quench_number_radix",
            frames::quench_number_radix as *const () as usize,
        ),
        ("quench_sites", frames::quench_sites as *const () as usize),
        ("quench_throw", unwind::quench_throw as *const () as usize),
        (
            "quench_text_begin",
            edges::quench_text_begin as *const () as usize,
        ),
        (
            "quench_text_bytes",
            edges::quench_text_bytes as *const () as usize,
        ),
        (
            "quench_text_integer",
            edges::quench_text_integer as *const () as usize,
        ),
        (
            "quench_text_end",
            edges::quench_text_end as *const () as usize,
        ),
        (
            "quench_line_number",
            edges::quench_line_number as *const () as usize,
        ),
        (
            "quench_text_number",
            edges::quench_text_number as *const () as usize,
        ),
        (
            "quench_text_string",
            frames::quench_text_string as *const () as usize,
        ),
        (
            "quench_array_reserve",
            arena::quench_array_reserve as *const () as usize,
        ),
        (
            "quench_input_read",
            edges::quench_input_read as *const () as usize,
        ),
        (
            "quench_input_line",
            input::quench_input_line as *const () as usize,
        ),
        (
            "quench_input_line_end",
            edges::quench_input_line_end as *const () as usize,
        ),
        (
            "quench_withhold",
            super::fallback::quench_withhold as *const () as usize,
        ),
        (
            "quench_restart",
            super::fallback::quench_restart as *const () as usize,
        ),
        (
            "quench_strings_equal",
            edges::quench_strings_equal as *const () as usize,
        ),
        (
            "quench_regexp_find",
            regexp_edges::quench_regexp_find as *const () as usize,
        ),
        (
            "quench_regexp_replace",
            regexp_edges::quench_regexp_replace as *const () as usize,
        ),
        (
            "quench_regexp_reset",
            regexp_edges::quench_regexp_reset as *const () as usize,
        ),
        (
            "quench_text_substring",
            string_slice_edges::quench_text_substring as *const () as usize,
        ),
        (
            "quench_string_units",
            string_slice_edges::quench_string_units as *const () as usize,
        ),
        (
            "quench_string_unit",
            string_slice_edges::quench_string_unit as *const () as usize,
        ),
        // The bump record, the support symbol past the edge rows (`BUMP_SYMBOL`): a datum, linked by its address.
        (
            BUMP_SYMBOL,
            core::ptr::addr_of!(collector::quench_bump) as usize,
        ),
    ];
    let preserving = preserving_rows();
    rows.iter()
        .chain(&preserving)
        .find(|(row, _)| *row == name)
        .map(|(_, address)| *address)
}

/// The trampolines of the rare rows a caller keeps every register across (`lower::PRESERVING`).
#[cfg(target_arch = "x86_64")]
fn preserving_rows() -> [(&'static str, usize); 1] {
    [(
        "quench_array_reserve_preserving",
        preserving::quench_array_reserve_preserving as *const () as usize,
    )]
}
#[cfg(not(target_arch = "x86_64"))]
fn preserving_rows() -> [(&'static str, usize); 0] {
    []
}

/// Ignores `SIGPIPE`, as Node does.
extern "C" fn quench_ignore_sigpipe() {
    // SAFETY: setting a signal's disposition to ignore.
    unsafe { libc::signal(libc::SIGPIPE, libc::SIG_IGN) };
    null_check::install();
}

/// Ends the run with the uncaught error record `error`, as the support object's `uncaught` does.
fn uncaught(error: usize) -> ! {
    // SAFETY: a thrown value is an error record (`kinds::Val::Failure`).
    let (name, message) = unsafe { unwind::describe(error) };
    let mut line = name.to_vec();
    if !message.is_empty() {
        line.extend_from_slice(b": ");
        line.extend_from_slice(message);
    }
    line.push(b'\n');
    // SAFETY: writing the line to standard error, then ending the process.
    unsafe {
        quench_put(libc::STDERR_FILENO, line.as_ptr(), line.len());
        super::fallback::release();
        libc::_exit(unwind::UNCAUGHT_STATUS)
    }
}

/// The implicit null check of a residual program run in this process (the support object's
/// `null_fault`): a fault on the first page is a null object's field read, which throws the
/// TypeError to its handler or ends the run with it uncaught; any other fault goes to the handler
/// the engine had installed.
mod null_check {
    use std::sync::OnceLock;

    /// The bytes past address 0 that no mapping holds (`heap::NULL_FAULT_BYTES`).
    const NULL_PAGE: usize = super::super::heap::NULL_FAULT_BYTES;

    /// The disposition before ours, which every other fault is handed back to.
    static PREVIOUS: OnceLock<libc::sigaction> = OnceLock::new();

    pub(super) fn install() {
        // SAFETY: an all-zero `sigaction` is a valid value to fill.
        let mut action: libc::sigaction = unsafe { std::mem::zeroed() };
        action.sa_sigaction = fault as *const () as usize;
        action.sa_flags = libc::SA_SIGINFO;
        // SAFETY: as above; the kernel writes the previous disposition there.
        let mut previous: libc::sigaction = unsafe { std::mem::zeroed() };
        // SAFETY: both point at valid `sigaction`s.
        if unsafe { libc::sigaction(libc::SIGSEGV, &action, &mut previous) } == 0 {
            let _ = PREVIOUS.set(previous);
        }
    }

    extern "C" fn fault(_signal: i32, info: *mut libc::siginfo_t, context: *mut libc::c_void) {
        // SAFETY: the kernel passes the fault's `siginfo_t`.
        let address = unsafe { (*info).si_addr() } as usize;
        if address < NULL_PAGE {
            let error = (&raw const super::unwind::NULL_READ) as usize;
            // SAFETY: the kernel passes the fault's context, in the residual program's code.
            if unsafe { super::unwind::resume_fault(context.cast(), error) } {
                return;
            }
            super::uncaught(error);
        }
        // Any other fault: the previous disposition again, and the return re-runs the faulting access under it.
        if let Some(previous) = PREVIOUS.get() {
            // SAFETY: restoring a disposition the kernel handed back.
            unsafe { libc::sigaction(libc::SIGSEGV, previous, std::ptr::null_mut()) };
        }
    }
}

/// Writes all of `bytes` to `fd`, as the support object's `quench_put` does, unless the image withholds its output
/// (`fallback`).
///
/// # Safety
/// `bytes` must address `length` readable bytes.
unsafe fn quench_put(fd: i32, bytes: *const u8, length: usize) {
    // SAFETY: the caller's contract.
    if !super::fallback::withheld(fd, unsafe { core::slice::from_raw_parts(bytes, length) }) {
        // SAFETY: the caller's contract.
        unsafe { write_all(fd, bytes, length) }
    }
}

/// Writes all of `bytes` to `fd`: a closed or failing descriptor ends the write.
///
/// # Safety
/// `bytes` must address `length` readable bytes.
pub(super) unsafe fn write_all(fd: i32, bytes: *const u8, length: usize) {
    let mut at = 0;
    while at < length {
        // SAFETY: `at < length`, inside the caller's bytes.
        let written = unsafe { libc::write(fd, bytes.add(at).cast(), length - at) };
        if written <= 0 {
            return;
        }
        at += written as usize;
    }
}

/// The calls the edge rows make of the system (`replay_support/bare.rs` in an image).
mod system {
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// The shortest digits of a Number: the VM's own (Ryu), which match the strict image's exact ones.
    pub(super) use quench_runtime::number_to_string::shortest_digits;

    /// The arena's reservation: address space only, which the kernel backs as it is touched.
    /// Where the system refuses that much (strict overcommit, or under valgrind), half of it is
    /// asked for, down to `LEAST_RESERVED_BYTES`.
    const RESERVED_BYTES: usize = 1 << 36;
    const LEAST_RESERVED_BYTES: usize = 1 << 24;
    static BASE: AtomicUsize = AtomicUsize::new(0);
    static RESERVED: AtomicUsize = AtomicUsize::new(0);

    /// Reads up to `length` bytes from `fd` into `bytes` with one `read(2)`: the count, 0 at end of input.
    ///
    /// # Safety
    /// `bytes` must address `length` writable bytes.
    pub(super) unsafe fn read(fd: i32, bytes: *mut u8, length: usize) -> isize {
        // SAFETY: the caller's contract.
        unsafe { libc::read(fd, bytes.cast(), length) }
    }

    /// The image's argument count: its own path, then the guest's arguments.
    pub(super) fn argument_count() -> usize {
        1 + super::ARGUMENTS.get().map_or(0, Vec::len)
    }

    /// Argument `index`; 0 is the image's own path, which the edge rows read elsewhere.
    pub(super) fn argument(index: usize) -> Option<&'static [u8]> {
        super::ARGUMENTS
            .get()?
            .get(index.checked_sub(1)?)
            .map(Vec::as_slice)
    }

    /// Writes this executable's path into `buffer`: its length.
    pub(super) fn executable_path(buffer: &mut [u8]) -> usize {
        let path = std::env::current_exe()
            .map(|path| path.into_os_string().into_encoded_bytes())
            .unwrap_or_default();
        let length = path.len().min(buffer.len());
        buffer[..length].copy_from_slice(&path[..length]);
        length
    }

    /// The time now, in whole milliseconds since the epoch, as `Date.now()` reads it.
    pub(super) fn time_value() -> f64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0.0, |since| since.as_millis() as f64)
    }

    /// The monotonic clock, in nanoseconds: what the collector times its work and the run's between collections by.
    pub(super) fn monotonic_nanos() -> u64 {
        static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
        START.get_or_init(std::time::Instant::now).elapsed().as_nanos() as u64
    }

    /// The arena grows within one reservation, so memory past a mark stays next to it.
    pub(super) const CONTIGUOUS: bool = true;

    pub(super) fn exit(status: i32) -> ! {
        super::super::fallback::release();
        std::process::exit(status)
    }

    /// Moves the arena's end to `end` inside its reservation, `0` asking where it starts: the
    /// end then, which falls short of `end` past the reservation.
    pub(super) fn grow(end: usize) -> usize {
        let base = match BASE.load(Ordering::Relaxed) {
            0 => reserve_arena(),
            base => base,
        };
        match (base, end) {
            (0, _) => 0,
            (_, 0) => base,
            _ => end.min(base + RESERVED.load(Ordering::Relaxed)),
        }
    }

    /// Reserves the arena's region: its base, `0` where the system gives none.
    fn reserve_arena() -> usize {
        let mut size = RESERVED_BYTES;
        while size >= LEAST_RESERVED_BYTES {
            let base = reserve(size) as usize;
            if base != 0 {
                RESERVED.store(size, Ordering::Relaxed);
                BASE.store(base, Ordering::Relaxed);
                return base;
            }
            size /= 2;
        }
        0
    }

    /// Reserves `bytes` of private memory the kernel backs as it is touched: its address, null where
    /// the system refuses.
    pub(super) fn reserve(bytes: usize) -> *mut u8 {
        // SAFETY: a fresh private anonymous mapping, which nothing else addresses.
        let base = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                bytes,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_PRIVATE | libc::MAP_ANONYMOUS | libc::MAP_NORESERVE,
                -1,
                0,
            )
        };
        match base == libc::MAP_FAILED {
            true => std::ptr::null_mut(),
            false => base.cast(),
        }
    }
}

#[cfg(all(
    test,
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]
mod tests {
    use super::unwind::context;

    #[cfg(target_arch = "x86_64")]
    #[test]
    fn verify_ucontext_offsets() {
        let uc = std::mem::MaybeUninit::<libc::ucontext_t>::zeroed();
        let base = uc.as_ptr() as usize;
        // SAFETY: computing field offsets within a zeroed `ucontext_t` without reading values.
        let greg = |index: libc::c_int| unsafe {
            let gregs = &raw const (*uc.as_ptr()).uc_mcontext.gregs;
            (gregs
                .cast::<u8>()
                .add((index as usize) * core::mem::size_of::<libc::greg_t>()) as usize)
                - base
        };
        assert_eq!(greg(libc::REG_RBP), context::FP);
        assert_eq!(greg(libc::REG_RSP), context::SP);
        assert_eq!(greg(libc::REG_RIP), context::PC);
        assert_eq!(greg(libc::REG_RAX), context::PAYLOAD);
        assert_eq!(context::LINK, None);
    }

    #[cfg(target_arch = "aarch64")]
    #[test]
    fn verify_ucontext_offsets() {
        let uc = std::mem::MaybeUninit::<libc::ucontext_t>::zeroed();
        let base = uc.as_ptr() as usize;
        // SAFETY: computing field offsets within a zeroed `ucontext_t` without reading values.
        let reg = |index: usize| unsafe {
            let regs = &raw const (*uc.as_ptr()).uc_mcontext.regs;
            (regs.cast::<u8>().add(index * core::mem::size_of::<u64>()) as usize) - base
        };
        assert_eq!(reg(29), context::FP);
        assert_eq!(reg(31), context::SP);
        assert_eq!(reg(32), context::PC);
        assert_eq!(reg(0), context::PAYLOAD);
        assert_eq!(context::LINK, Some(reg(30)));
    }
}
