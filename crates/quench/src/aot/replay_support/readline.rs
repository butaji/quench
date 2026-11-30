//! The residual image's readline host: a blocking question over standard input and the close
//! a program calls itself. The interface is the process's own stdin/stdout, as the demo's
//! `createInterface` makes it; lines are read one byte at a time so no buffered input is lost.

/// The longest line the host keeps.
const LINE_BYTES: usize = 4096;
/// Standard input and output.
const STDIN: i32 = 0;
const STDOUT: i32 = 1;

static mut LINE: [u8; LINE_BYTES] = [0; LINE_BYTES];

/// Writes `prompt`, reads one line from standard input without its newline, and returns its
/// bytes with their length in `length`.
///
/// # Safety
/// `prompt` must address `prompt_length` readable bytes and `length` must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn quench_readline_question(prompt: *const u8, prompt_length: usize, length: *mut usize) -> *const u8 {
    if !prompt.is_null() {
        // SAFETY: the caller's contract.
        unsafe { super::quench_put(STDOUT, prompt, prompt_length) };
    }
    let mut read = 0;
    while read < LINE_BYTES {
        let mut byte = 0u8;
        // SAFETY: one writable byte.
        let got = unsafe { super::system::read(STDIN, &mut byte, 1) };
        if got <= 0 || byte == b'\n' { break; }
        // SAFETY: `read < LINE_BYTES`.
        unsafe { LINE[read] = byte };
        read += 1;
    }
    // SAFETY: the caller's contract.
    unsafe { *length = read };
    (&raw const LINE).cast()
}

/// A `readline` interface's close: the host keeps no state across it.
#[unsafe(no_mangle)]
pub extern "C" fn quench_readline_close() {}
