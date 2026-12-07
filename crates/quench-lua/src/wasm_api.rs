//! The compiler as a WebAssembly module, so a running program's `load` compiles Lua on the same
//! engine: the host copies source bytes into `alloc`ed memory, calls `compile`, then reads the
//! result (`result_ptr`, `result_len`; `result_ok` is 1 for JavaScript, 0 for an error message).
//! `compile`'s argument is 1 when the running program carries generator twins (`lower_chunk`).

use std::cell::RefCell;

thread_local! {
    static INPUT: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
    static OUTPUT: RefCell<(bool, Vec<u8>)> = const { RefCell::new((false, Vec::new())) };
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
pub extern "C" fn compile(program_twins: u32) {
    let result = INPUT.with_borrow(|input| crate::lower_chunk(input, program_twins != 0));
    OUTPUT.with_borrow_mut(|output| {
        *output = match result {
            Ok(js) => (true, js.into_bytes()),
            Err(error) => (false, error.to_string().into_bytes()),
        };
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn result_ok() -> u32 {
    OUTPUT.with_borrow(|output| u32::from(output.0))
}

#[unsafe(no_mangle)]
pub extern "C" fn result_ptr() -> *const u8 {
    OUTPUT.with_borrow(|output| output.1.as_ptr())
}

#[unsafe(no_mangle)]
pub extern "C" fn result_len() -> usize {
    OUTPUT.with_borrow(|output| output.1.len())
}
