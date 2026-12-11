//! The compiler as a WebAssembly module, so a running program's `load` compiles Lua on the same
//! engine: the host copies source bytes into `alloc`ed memory, calls `compile`, then reads the
//! result (`result_ptr`, `result_len`; `result_ok` is 1 for JavaScript, 0 for an error message,
//! whose `result_reach` is the error's `Error::reach`).
//! `compile`'s argument is one options word (`Options::word`): the running program's lowering
//! modes and the chunk's index in the library's chunk table.

use std::cell::RefCell;

thread_local! {
    static INPUT: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
    static OUTPUT: RefCell<(bool, Vec<u8>)> = const { RefCell::new((false, Vec::new())) };
    static REACH: RefCell<usize> = const { RefCell::new(0) };
}

#[unsafe(no_mangle)]
pub extern "C" fn alloc(len: usize) -> *mut u8 {
    INPUT.with_borrow_mut(|input| {
        input.clear();
        input.resize(len, 0);
        input.as_mut_ptr()
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn compile(options: u32) {
    let result = INPUT.with_borrow(|input| crate::lower_chunk(input, crate::Options::from_word(options)));
    OUTPUT.with_borrow_mut(|output| {
        *output = match result {
            Ok(js) => (true, js.into_bytes()),
            Err(error) => {
                REACH.set(error.reach);
                (false, message_bytes(&error.to_string()))
            }
        };
    });
}

/// A compile error's bytes: its message holds one char per source byte (`lex::byte_text`).
fn message_bytes(message: &str) -> Vec<u8> {
    message.chars().map(|c| u8::try_from(c).expect("a message char is a byte")).collect()
}

#[unsafe(no_mangle)]
pub extern "C" fn result_ok() -> u32 {
    OUTPUT.with_borrow(|output| u32::from(output.0))
}

#[unsafe(no_mangle)]
pub extern "C" fn result_reach() -> usize {
    REACH.with_borrow(|reach| *reach)
}

#[unsafe(no_mangle)]
pub extern "C" fn result_ptr() -> *const u8 {
    OUTPUT.with_borrow(|output| output.1.as_ptr())
}

#[unsafe(no_mangle)]
pub extern "C" fn result_len() -> usize {
    OUTPUT.with_borrow(|output| output.1.len())
}
