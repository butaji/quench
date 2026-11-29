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

#[cfg(all(target_os = "linux", any(target_arch = "x86_64", target_arch = "aarch64")))]
#[path = "replay_support/bare.rs"]
mod system;

#[cfg(not(all(target_os = "linux", any(target_arch = "x86_64", target_arch = "aarch64"))))]
#[path = "replay_support/libc.rs"]
mod system;

#[path = "replay_support/edges.rs"]
mod edges;
#[path = "replay_support/arena.rs"]
mod arena;

#[path = "replay_support/number_text.rs"]
mod number_text;

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    loop {}
}

/// Ignores `SIGPIPE`, as Node does: a write to a closed pipe fails instead of ending the run.
#[unsafe(no_mangle)]
pub extern "C" fn quench_ignore_sigpipe() {
    system::ignore_sigpipe();
}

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
pub unsafe extern "C" fn quench_environment_is(name: *const u8, value: *const u8, length: usize) -> i32 {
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
    i32::from(color_depth::should_colorize(&ProcessEnvironment, system::is_terminal(fd)))
}
