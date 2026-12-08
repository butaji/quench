//! What a strict image links beside the code `quench compile` emits for it (`aot::replay`):
//! the start of the process, the questions an image asks as it starts, and a write that
//! completes. `build.rs` compiles it to an object the compiler carries.
//!
//! On Linux x86-64 and AArch64 it is the whole run time: it starts the process (`_start`),
//! reads the environment from the start's stack and makes the kernel's calls itself, so an
//! image is one static executable with no loader, no C library and nothing to relocate. Where
//! that is not so (`libc` below) it calls the C library, which the image links.
#![no_std]
#![no_builtins]

#[path = "../modules/color_depth.rs"]
#[allow(dead_code)]
mod color_depth;

#[cfg(all(
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]
#[path = "replay_support/bare.rs"]
mod system;

#[cfg(not(all(
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
)))]
#[path = "replay_support/libc.rs"]
mod system;

#[path = "replay_support/arena.rs"]
mod arena;
#[cfg(target_arch = "x86_64")]
#[path = "replay_support/preserving.rs"]
mod preserving;
#[path = "replay_support/collector.rs"]
mod collector;
#[path = "../modules/readline_rules.rs"]
mod readline_rules;
#[path = "replay_support/edges.rs"]
mod edges;
#[path = "replay_support/frames.rs"]
mod frames;
#[path = "../../../quench-runtime/src/number_shortest.rs"]
mod number_shortest;
/// Standard input's lines, which only a residual image reads (`aot::residual`, bare targets alone).
#[cfg(all(
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]
#[path = "replay_support/input.rs"]
mod input;
#[cfg(all(
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]
#[path = "../../../quench-runtime/src/line_terminators.rs"]
mod line_terminators;
#[cfg(all(
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]
#[path = "replay_support/utf8.rs"]
mod utf8;

#[path = "replay_support/number_text.rs"]
mod number_text;

/// The words of the site table the build writes (one definition with the build's).
#[path = "../../../quench-runtime/src/vm/jit_backend/site_layout.rs"]
mod site_layout;
/// Where a throw resumes (one definition with the process's own residual run).
#[path = "residual/unwind.rs"]
#[allow(dead_code)]
mod unwind;

/// The engine's Math bodies, which the edge rows run as they are (one definition of each).
#[path = "../../../quench-runtime/src/staged/fdlibm_exponential.rs"]
#[allow(dead_code)]
mod fdlibm_exponential;
/// The engine's `toFixed` and `toPrecision` texts, which the edge rows write as they are.
#[path = "../../../quench-runtime/src/number_radix.rs"]
mod number_radix;
#[path = "../../../quench-runtime/src/number_format.rs"]
#[allow(dead_code)]
mod number_format;

/// The wall clock's `timespec`, in words: whole seconds, then nanoseconds.
const TIMESPEC_WORDS: usize = 2;
/// Milliseconds in a second, as the `Date.now` clock counts them.
const MILLISECONDS_PER_SECOND: f64 = 1000.0;
/// Nanoseconds in a millisecond, as the `timespec` counts them.
const NANOSECONDS_PER_MILLISECOND: i64 = 1_000_000;
/// Nanoseconds in a second: the monotonic clock's unit (`system::monotonic_nanos`).
const NANOSECONDS_PER_SECOND: i64 = NANOSECONDS_PER_MILLISECOND * MILLISECONDS_PER_SECOND as i64;
/// The disposition that ignores a signal (`SIG_IGN`).
const SIG_IGN: usize = 1;
/// Standard input's descriptor.
const STANDARD_INPUT: i32 = 0;

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    loop {}
}

/// Sets the signal dispositions a program runs under: `SIGPIPE` ignored, as Node does (a write to
/// a closed pipe fails instead of ending the run), and a fault on the first page raising the
/// TypeError of a null object's field read (`null_fault`).
#[unsafe(no_mangle)]
pub extern "C" fn quench_ignore_sigpipe() {
    system::ignore_sigpipe();
    system::on_fault(null_fault as *const () as usize);
}

/// The bytes past address 0 that no mapping holds: a residual image reads a maybe-null object's
/// field with no test (`aot::residual::heap::NULL_FAULT_BYTES`), so a null one faults here.
const NULL_PAGE: usize = 4096;
/// Where the faulting address lies in the kernel's `siginfo_t`: after three `i32`s and padding.
const SIGINFO_ADDRESS: usize = 16;
/// Standard error.
const STDERR: i32 = 2;

/// The implicit null check: a fault on the first page is a null object's field read, which throws the TypeError:
/// to the handler its frames' call sites name (`unwind::resume_fault`), else the run ends with it uncaught. Any
/// other fault takes the default disposition again and recurs as it would have.
extern "C" fn null_fault(_signal: i32, info: *const u8, context: *mut u8) {
    // SAFETY: the kernel passes its `siginfo_t`, whose fault address lies at `SIGINFO_ADDRESS`.
    let address = unsafe { info.add(SIGINFO_ADDRESS).cast::<usize>().read_unaligned() };
    if address < NULL_PAGE {
        let error = (&raw const unwind::NULL_READ) as usize;
        // SAFETY: the kernel passes the fault's context, in the image's code.
        if unsafe { unwind::resume_fault(context, error) } {
            return;
        }
        uncaught(error);
    }
    system::on_fault(SIG_DFL);
}

/// Ends the run with the uncaught error record `error`: its class name and message on standard error, as a line.
fn uncaught(error: usize) -> ! {
    // SAFETY: a thrown value is an error record (`kinds::Val::Failure`).
    let (name, message) = unsafe { unwind::describe(error) };
    // SAFETY: each part is readable for its length.
    unsafe {
        quench_put(STDERR, name.as_ptr(), name.len());
        if !message.is_empty() {
            quench_put(STDERR, SEPARATOR.as_ptr(), SEPARATOR.len());
            quench_put(STDERR, message.as_ptr(), message.len());
        }
        quench_put(STDERR, b"\n".as_ptr(), 1);
    }
    system::exit(unwind::UNCAUGHT_STATUS)
}

/// What separates an error's class name from its message where the run prints it.
const SEPARATOR: &[u8] = b": ";

/// The default disposition of a signal.
const SIG_DFL: usize = 0;

/// Writes all of `bytes` to `fd`: a closed or failing descriptor ends the write, as Node's
/// stdio writes ignore such a failure.
///
/// # Safety
/// `bytes` must address `length` readable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn quench_put(fd: i32, bytes: *const u8, length: usize) {
    let mut at = 0;
    while at < length {
        // SAFETY: `at < length`, inside the caller's bytes.
        let written = unsafe { system::write(fd, bytes.add(at), length - at) };
        if written <= 0 {
            return;
        }
        at += written as usize;
    }
}

/// Whether `fd` is a terminal (`Question::Terminal`).
#[unsafe(no_mangle)]
pub extern "C" fn quench_terminal(fd: i32) -> i32 {
    i32::from(system::is_terminal(fd))
}

/// The bytes of a NUL-terminated C string.
///
/// # Safety
/// `text` must end with a NUL and outlive the image's run.
unsafe fn c_bytes(text: *const u8) -> &'static [u8] {
    let mut length = 0;
    // SAFETY: the caller's contract.
    while unsafe { *text.add(length) } != 0 {
        length += 1;
    }
    // SAFETY: `length` bytes precede the NUL.
    unsafe { core::slice::from_raw_parts(text, length) }
}

/// Whether the variable `name` (NUL-terminated) is set to the `length` bytes at `value`
/// (`Question::Environment`).
///
/// # Safety
/// `name` must end with a NUL, and `value` address `length` readable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn quench_environment_is(
    name: *const u8,
    value: *const u8,
    length: usize,
) -> i32 {
    // SAFETY: the caller's contract.
    let (name, value) = unsafe { (c_bytes(name), core::slice::from_raw_parts(value, length)) };
    i32::from(system::variable(name) == Some(value))
}

/// The process's environment, as `getColorDepth` reads it.
struct ProcessEnvironment;

impl color_depth::Environment for ProcessEnvironment {
    type Text = &'static [u8];

    fn variable(&self, name: &str) -> Option<&'static [u8]> {
        system::variable(name.as_bytes())
    }

    fn has(&self, name: &str) -> bool {
        self.variable(name).is_some()
    }
}

/// Whether the console colorizes what it writes to `fd` (`Question::Colorize`).
#[unsafe(no_mangle)]
pub extern "C" fn quench_colorize(fd: i32) -> i32 {
    i32::from(color_depth::should_colorize(
        &ProcessEnvironment,
        system::is_terminal(fd),
    ))
}
