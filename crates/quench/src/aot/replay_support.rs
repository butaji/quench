//! What an image links beside the code `quench compile` emits for it (`aot::image_link`):
//! the start of the process and a write that completes. `build.rs` compiles it to an object the compiler carries.
//!
//! On Linux x86-64 and AArch64 it is the whole run time: it starts the process (`_start`),
//! reads the arguments from the start's stack and makes the kernel's calls itself, so an
//! image is one static executable with no loader, no C library and nothing to relocate. Where
//! that is not so (`libc` below) it calls the C library, which the image links.
#![no_std]
#![no_builtins]

// The Rust test harness supplies the process entry, panic handler and libc.

#[cfg(all(
    not(test),
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]
#[path = "replay_support/bare.rs"]
mod system;

#[cfg(not(all(
    not(test),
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
#[path = "../../../quench-node/src/modules/readline_rules.rs"]
mod readline_rules;
#[path = "replay_support/edges.rs"]
mod edges;
#[path = "replay_support/frames.rs"]
mod frames;
#[path = "../../../quench-layout/src/number_shortest.rs"]
mod number_shortest;
/// The value encoding, the rows' own (`staged::value_encoding::ValueLayout`). It reads `crate::float_layout` below.
#[path = "../../../quench-layout/src/value_encoding.rs"]
mod value_encoding;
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
#[path = "../../../quench-layout/src/line_terminators.rs"]
mod line_terminators;
/// Layout shared by the text encoder and the optional input decoder.
mod utf8 {
    /// The top two bits of a UTF-8 byte, and their value in a byte that continues a character (`10xxxxxx`).
    pub(super) const CONTINUATION_MASK: u8 = 0xC0;
    pub(super) const CONTINUATION_TAG: u8 = 0x80;
    pub(super) const CONTINUATION_SHIFT: u32 = 6;
    /// The first code point past the Basic Multilingual Plane, and a surrogate pair's halves.
    pub(super) const SUPPLEMENTARY: u32 = 0x1_0000;
}

#[path = "replay_support/number_text.rs"]
mod number_text;
#[path = "replay_support/numeral_radix.rs"]
mod numeral_radix;
#[path = "replay_support/lua_number.rs"]
mod lua_number;

/// The words of the site table the build writes (one definition with the build's).
#[path = "../../../quench-layout/src/site_layout.rs"]
mod site_layout;
/// The kinds a thrown value takes, the throw edge's kind argument (one definition with the driver's `Thrown`).
#[path = "../../../quench-facts/src/thrown_kind.rs"]
#[allow(dead_code)]
mod thrown_kind;
/// Where a throw resumes (one definition with the process's own residual run).
/// The Error classes and the record layout (one definition with the solver's `staged::error_class`).
#[path = "../../../quench-runtime/src/staged/error_class.rs"]
#[allow(dead_code)]
mod error_class;
#[path = "unwind.rs"]
#[allow(dead_code)]
mod unwind;

/// The engine's Math bodies, which the edge rows run as they are (one definition of each).
#[path = "../../../quench-layout/src/fdlibm_exponential.rs"]
#[allow(dead_code)]
mod fdlibm_exponential;
/// The engine's `toFixed` and `toPrecision` texts, which the edge rows write as they are.
#[path = "../../../quench-layout/src/number_radix.rs"]
mod number_radix;
/// The binary64 layout `number_format.rs` decodes by (one definition with the engine's).
#[path = "../../../quench-layout/src/float_layout.rs"]
#[allow(dead_code)]
mod float_layout;
#[path = "../../../quench-layout/src/number_format.rs"]
#[allow(dead_code)]
mod number_format;

/// The wall clock's `timespec`, in words: whole seconds, then nanoseconds.
const TIMESPEC_WORDS: usize = 2;
/// Milliseconds in a second, as the `Date.now` clock counts them.
const MILLISECONDS_PER_SECOND: f64 = 1000.0;
/// Nanoseconds in a millisecond, as the `timespec` counts them.
const NANOSECONDS_PER_MILLISECOND: i64 = 1_000_000;
/// The disposition that ignores a signal (`SIG_IGN`).
const SIG_IGN: usize = 1;
/// Standard input's descriptor.
const STANDARD_INPUT: i32 = 0;

#[cfg(not(test))]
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
        uncaught(error, thrown_kind::ERROR_RECORD);
    }
    system::on_fault(SIG_DFL);
}

/// Ends the run with the uncaught throw `error` of kind `kind` (`thrown_kind`): its line on standard error.
fn uncaught(error: usize, kind: i32) -> ! {
    // SAFETY: the throw passes the thrown word of its kind.
    write_described(unsafe { unwind::describe(error, kind) });
    put(b"\n");
    system::exit(unwind::UNCAUGHT_STATUS)
}

/// Writes what an uncaught throw prints: an error record's class name and message, a string's text, or `Uncaught` and a
/// Number's text as the interpreter's uncaught line does.
fn write_described(described: unwind::Described<'_>) {
    match described {
        unwind::Described::Record(name, message) => {
            put(name);
            if !message.is_empty() {
                put(SEPARATOR);
                put(message);
            }
        }
        unwind::Described::Text(text) => put(text),
        unwind::Described::Number(value) => {
            let mut text = [0u8; number_format::FORMAT_BYTES];
            let written = edges::to_string(value, &mut text);
            put(UNCAUGHT_NUMBER);
            put(text.get(..written).unwrap_or_default());
        }
    }
}

/// Writes `bytes` to standard error.
fn put(bytes: &[u8]) {
    // SAFETY: the slice is readable for its length.
    unsafe { quench_put(STDERR, bytes.as_ptr(), bytes.len()) }
}

/// What separates an error's class name from its message where the run prints it.
const SEPARATOR: &[u8] = b": ";
/// What precedes a thrown Number's text where the run prints it, as the interpreter's uncaught line does.
const UNCAUGHT_NUMBER: &[u8] = b"Uncaught ";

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
