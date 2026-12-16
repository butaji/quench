//! The marks the link order places around the code every run's start executes
//! (`link/x86_64-linux.order`, `tools/link-order.sh`): each is a function whose address bounds
//! the block. The CLI links its segments on huge page boundaries (`build.rs`).

/// The first function of the code every run's start executes, which the link order places
/// together, ahead of `quench_start_text_end`.
#[unsafe(no_mangle)]
#[inline(never)]
pub extern "C" fn quench_start_text_begin() -> u32 {
    std::hint::black_box(1)
}

/// The value `quench_start_text_end` returns.
const START_TEXT_END_MARK: u32 = 2;

/// The function the link order places right after the start's code.
#[unsafe(no_mangle)]
#[inline(never)]
pub extern "C" fn quench_start_text_end() -> u32 {
    std::hint::black_box(START_TEXT_END_MARK)
}

/// The value `quench_interpreter_start_text_begin` returns.
const INTERPRETER_START_TEXT_BEGIN_MARK: u32 = 5;
/// The value `quench_lua_start_text_begin` returns.
const LUA_START_TEXT_BEGIN_MARK: u32 = 3;
/// The value `quench_lua_start_text_end` returns.
const LUA_START_TEXT_END_MARK: u32 = 4;

/// The first function of the code a JavaScript start executes without the JIT: the link order
/// places the code only the JIT's start executes ahead of it in the block.
#[unsafe(no_mangle)]
#[inline(never)]
pub extern "C" fn quench_interpreter_start_text_begin() -> u32 {
    std::hint::black_box(INTERPRETER_START_TEXT_BEGIN_MARK)
}

/// The first function of the code a Lua start executes. The link order places what it shares
/// with the JavaScript start from here to `quench_start_text_end`, then what only a Lua start
/// executes, up to `quench_lua_start_text_end`: one span.
#[unsafe(no_mangle)]
#[inline(never)]
pub extern "C" fn quench_lua_start_text_begin() -> u32 {
    std::hint::black_box(LUA_START_TEXT_BEGIN_MARK)
}

/// The function the link order places right after the Lua start's code.
#[unsafe(no_mangle)]
#[inline(never)]
pub extern "C" fn quench_lua_start_text_end() -> u32 {
    std::hint::black_box(LUA_START_TEXT_END_MARK)
}
