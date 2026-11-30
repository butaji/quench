//! The residual image's readline host: the process's own stdin/stdout as a non-terminal
//! interface. A question writes its prompt and answers with the next line; `on('line')`
//! listeners are called for the lines that arrive after the question, and `on('close')` once
//! when the input ends or the program closes the interface.
//!
//! Lines are taken from the chunks the descriptor delivers, as Node's non-terminal interface
//! takes them from its data events: a chunk that completes the question's line also carries
//! the lines after it, and those are dispatched before the question's promise resumes (so a
//! listener still absent sees none of them), while a line that arrives later is dispatched to
//! the listener. A final line without its newline is the line the stream ends on. A line
//! longer than the host's chunk is truncated there (`CHUNK_BYTES`), the one bound this
//! interface keeps.

/// Standard input and output.
const STDIN: i32 = 0;
const STDOUT: i32 = 1;
/// The bytes of one input chunk, and of the longest line the host keeps: one chunk.
const CHUNK_BYTES: usize = 65_536;
const LINE_BYTES: usize = CHUNK_BYTES;
/// The longest prompt the host keeps.
const PROMPT_BYTES: usize = 4096;
/// The `on` events, as the lowering numbers them.
const EVENT_LINE: i32 = 0;
const EVENT_CLOSE: i32 = 1;

/// The input chunk, its first unread byte and its end.
static mut CHUNK: [u8; CHUNK_BYTES] = [0; CHUNK_BYTES];
static mut START: usize = 0;
static mut END: usize = 0;
/// Whether the descriptor reported its end.
static mut ENDED: bool = false;
/// Whether the program closed its interface.
static mut CLOSED: bool = false;
/// Whether the listener loop ran, and whether the close listener was called.
static mut RAN: bool = false;
static mut CLOSE_CALLED: bool = false;
/// The line the host answers with, the question's answer past the drained lines, and the
/// interface's prompt.
static mut LINE: [u8; LINE_BYTES] = [0; LINE_BYTES];
static mut ANSWER: [u8; LINE_BYTES] = [0; LINE_BYTES];
static mut PROMPT: [u8; PROMPT_BYTES] = [0; PROMPT_BYTES];
static mut PROMPT_LENGTH: usize = 0;
/// The compiled listeners, by event.
static mut LINE_HANDLER: usize = 0;
static mut CLOSE_HANDLER: usize = 0;

/// Copies `count` bytes of the chunk from `from` into `LINE`, at most a line's worth.
fn copy_line(from: usize, count: usize) -> usize {
    let length = count.min(LINE_BYTES);
    // SAFETY: the run's one thread owns the chunk and the line; `from + length <= END` and
    // `length <= LINE_BYTES`.
    unsafe {
        core::ptr::copy_nonoverlapping((&raw const CHUNK).cast::<u8>().add(from), (&raw mut LINE).cast::<u8>(), length);
    }
    length
}

/// Takes the next complete line of the buffered chunk into `LINE`, without its newline: its
/// length, or `None` where the chunk holds no complete line.
fn buffered_line() -> Option<usize> {
    // SAFETY: the run's one thread owns the chunk.
    unsafe {
        let mut at = START;
        while at < END {
            // SAFETY: `at < END <= CHUNK_BYTES`.
            if unsafe { *(&raw const CHUNK).cast::<u8>().add(at) } == b'\n' {
                let mut length = copy_line(START, at - START);
                // SAFETY: `length <= LINE_BYTES`.
                if length == at - START && length > 0 && unsafe { *(&raw const LINE).cast::<u8>().add(length - 1) } == b'\r' {
                    length -= 1;
                }
                START = at + 1;
                return Some(length);
            }
            at += 1;
        }
        None
    }
}

/// The next line of standard input: its length in `LINE`, or `None` at the end of the input.
fn next_line() -> Option<usize> {
    loop {
        if let Some(length) = buffered_line() {
            return Some(length);
        }
        // SAFETY: the run's one thread owns the chunk and its bounds.
        unsafe {
            if ENDED {
                if START == END {
                    return None;
                }
                // A final line without its newline is the line the stream ends on.
                let length = copy_line(START, END - START);
                START = END;
                return Some(length);
            }
            if START > 0 {
                // SAFETY: the source and destination ranges are inside the chunk.
                core::ptr::copy((&raw const CHUNK).cast::<u8>().add(START), (&raw mut CHUNK).cast::<u8>(), END - START);
                END -= START;
                START = 0;
            }
            if END == CHUNK_BYTES {
                // A line longer than the chunk: its first line's worth is the line, and the
                // rest is dropped with the chunk.
                START = 0;
                END = 0;
                return Some(copy_line(0, LINE_BYTES));
            }
            let got = super::system::read(STDIN, (&raw mut CHUNK).cast::<u8>().add(END), CHUNK_BYTES - END);
            if got <= 0 {
                ENDED = true;
            } else {
                END += got as usize;
            }
        }
    }
}

/// Calls the listener `handler` (a compiled function of one line) with the line at
/// `LINE[..length]`.
///
/// # Safety
/// `handler` must be a residual function of one line parameter.
unsafe fn call_line(handler: usize, length: usize) {
    let function: extern "C" fn(*const u8, usize) = unsafe { core::mem::transmute(handler) };
    function((&raw const LINE).cast(), length)
}

/// Calls the close listener `handler` (a compiled function of no parameters).
///
/// # Safety
/// `handler` must be a residual function of no parameters.
unsafe fn call_close(handler: usize) {
    let function: extern "C" fn() = unsafe { core::mem::transmute(handler) };
    function()
}

/// Closes the interface: the loop stops and the close listener is called once.
fn close() {
    // SAFETY: the run's one thread owns the listeners.
    unsafe {
        CLOSED = true;
        if CLOSE_CALLED {
            return;
        }
        CLOSE_CALLED = true;
        if CLOSE_HANDLER != 0 {
            call_close(CLOSE_HANDLER);
        }
    }
}

/// Writes `prompt`, answers with the next line, and dispatches the rest of the chunk's lines:
/// they arrived with the question's line, before the question's promise resumes, as Node's
/// data event dispatches them.
///
/// # Safety
/// `prompt` must address `prompt_length` readable bytes and `length` must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn quench_readline_question(prompt: *const u8, prompt_length: usize, length: *mut usize) -> *const u8 {
    if !prompt.is_null() {
        // SAFETY: the caller's contract.
        unsafe { super::quench_put(STDOUT, prompt, prompt_length) };
    }
    let answer = next_line().unwrap_or(0);
    // SAFETY: the drained lines overwrite `LINE`, so the answer is kept apart first.
    unsafe {
        core::ptr::copy_nonoverlapping((&raw const LINE).cast::<u8>(), (&raw mut ANSWER).cast::<u8>(), answer);
    }
    while let Some(line) = buffered_line() {
        // SAFETY: the listener is a residual function of one line.
        unsafe {
            if LINE_HANDLER != 0 {
                call_line(LINE_HANDLER, line);
            }
        }
        if unsafe { CLOSED } {
            break;
        }
    }
    // SAFETY: the caller's contract; `ANSWER` holds the answer.
    unsafe {
        *length = answer;
    }
    (&raw const ANSWER).cast()
}

/// Registers the listener `handler` for the event `event`: the lowering numbers `line` 0 and
/// `close` 1.
#[unsafe(no_mangle)]
pub extern "C" fn quench_readline_on(event: i32, handler: usize) {
    // SAFETY: the run's one thread owns the listeners.
    unsafe {
        match event {
            EVENT_LINE => LINE_HANDLER = handler,
            EVENT_CLOSE => CLOSE_HANDLER = handler,
            _ => {}
        }
    }
}

/// Runs the interface's listener loop: each line after the question is dispatched to the line
/// listener until the program closes the interface or the input ends, then the close listener
/// is called once.
#[unsafe(no_mangle)]
pub extern "C" fn quench_readline_run() {
    // SAFETY: the run's one thread owns the loop and its state.
    unsafe {
        if RAN {
            return;
        }
        RAN = true;
        while !CLOSED {
            let Some(length) = next_line() else { break };
            if LINE_HANDLER != 0 {
                call_line(LINE_HANDLER, length);
            }
        }
        close();
    }
}

/// A `readline` interface's close: the listener loop stops and the close listener is called.
#[unsafe(no_mangle)]
pub extern "C" fn quench_readline_close() {
    // SAFETY: the run's one thread owns the interface.
    unsafe { CLOSED = true };
}

/// The prompt a `setPrompt` starts from: empty.
#[unsafe(no_mangle)]
pub extern "C" fn quench_readline_prompt_clear() {
    // SAFETY: the run's one thread owns the prompt.
    unsafe { PROMPT_LENGTH = 0 };
}

/// Appends `length` bytes at `bytes` to the prompt.
///
/// # Safety
/// `bytes` must address `length` readable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn quench_readline_prompt_text(bytes: *const u8, length: usize) {
    // SAFETY: the caller's contract.
    let text = unsafe { core::slice::from_raw_parts(bytes, length) };
    // SAFETY: the run's one thread owns the prompt.
    unsafe {
        for &byte in text {
            if PROMPT_LENGTH == PROMPT_BYTES {
                break;
            }
            *(&raw mut PROMPT).cast::<u8>().add(PROMPT_LENGTH) = byte;
            PROMPT_LENGTH += 1;
        }
    }
}

/// The history an interface joins: a non-terminal host records none, so `join` is empty.
///
/// # Safety
/// `length` must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn quench_readline_history_join(_separator: *const u8, _separator_length: usize, length: *mut usize) -> *const u8 {
    // SAFETY: the caller's contract.
    unsafe { *length = 0 };
    (&raw const LINE).cast()
}

/// Writes the prompt to standard output, as `rl.prompt()` does.
#[unsafe(no_mangle)]
pub extern "C" fn quench_readline_prompt() {
    // SAFETY: the prompt is written and read on the run's one thread.
    unsafe { super::quench_put(STDOUT, (&raw const PROMPT).cast(), PROMPT_LENGTH) };
}
