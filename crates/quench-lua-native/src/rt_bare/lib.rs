//! Bare `#![no_std]` runtime entry point, `_start` trampoline, and panic abort handler.

#![no_std]
#![no_builtins]
#![allow(dead_code, clippy::missing_safety_doc)]

use core::arch::global_asm;
use core::panic::PanicInfo;

#[path = "../abi.rs"]
mod abi;
mod closure;
mod gc;
mod math_rt;
mod packed;
mod stdlib;
mod stdlib_libs;
mod stdlib_mods;
mod str_fmt;
mod string;
mod struct_rt;
mod sys;
mod table;
mod table_iter;
mod unwind;
mod val;

unsafe extern "C" {
    fn lua_main() -> u64;
}

const ARGV_STR_STEP: isize = 1;
const EXIT_PANIC: i32 = 101;
const EXIT_SYSCALL_FAIL: i32 = 1;

global_asm!(
    ".global _start",
    "_start:",
    "mov rdi, [rsp]",
    "lea rsi, [rsp + 8]",
    "and rsp, -16",
    "mov rdx, rsp",
    "call {entry}",
    "mov rdi, rax",
    "call {exit}",
    entry = sym rt_entry,
    exit = sym exit_trampoline,
);

unsafe extern "C" fn exit_trampoline(code: i32) -> ! {
    unsafe { sys::exit_group(code) }
}

unsafe extern "C" fn rt_entry(argc: usize, argv: *const *const u8, stack_top: *const u64) -> i32 {
    unsafe {
        gc::init_gc(stack_top);
        stdlib::init_arg_table(argc, argv);
        let _ = lua_main();
        sys::flush_stdout();
    }
    0
}

#[panic_handler]
fn panic(_info: &PanicInfo<'_>) -> ! {
    unsafe { sys::exit_group(EXIT_PANIC) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn rt_exit_fail() -> ! {
    unsafe { sys::exit_group(EXIT_SYSCALL_FAIL) }
}

#[inline]
pub unsafe fn cstr_len(ptr: *const u8) -> usize {
    let mut len = 0;
    while unsafe { *ptr.add(len) } != 0 {
        len += ARGV_STR_STEP as usize;
    }
    len
}
