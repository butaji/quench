//! Minimal non-local jump unwind support for Lua `pcall` and `error`.

use core::arch::naked_asm;

use crate::abi::*;
use crate::gc;

const ERR_HANDLER_CAP: usize = 64;
const JMP_REGS: usize = 8;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct JmpBuf {
    pub regs: [u64; JMP_REGS],
}

impl JmpBuf {
    const fn empty() -> Self {
        Self { regs: [0; JMP_REGS] }
    }
}

struct HandlerFrame {
    jmp: JmpBuf,
    root_mark: *mut u64,
    err_val: u64,
}

impl HandlerFrame {
    const fn empty() -> Self {
        Self {
            jmp: JmpBuf::empty(),
            root_mark: core::ptr::null_mut(),
            err_val: 0,
        }
    }
}

static mut HANDLERS: [HandlerFrame; ERR_HANDLER_CAP] =
    [const { HandlerFrame::empty() }; ERR_HANDLER_CAP];
static mut HANDLER_DEPTH: usize = 0;

#[unsafe(naked)]
unsafe extern "C" fn setjmp_raw(_buf: *mut JmpBuf) -> i32 {
    naked_asm!(
        "mov [rdi + 0], rbx",
        "mov [rdi + 8], rbp",
        "mov [rdi + 16], r12",
        "mov [rdi + 24], r13",
        "mov [rdi + 32], r14",
        "mov [rdi + 40], r15",
        "lea rax, [rsp + 8]",
        "mov [rdi + 48], rax",
        "mov rax, [rsp]",
        "mov [rdi + 56], rax",
        "xor eax, eax",
        "ret",
    );
}

#[unsafe(naked)]
unsafe extern "C" fn longjmp_raw(_buf: *const JmpBuf, _val: i32) -> ! {
    naked_asm!(
        "mov rbx, [rdi + 0]",
        "mov rbp, [rdi + 8]",
        "mov r12, [rdi + 16]",
        "mov r13, [rdi + 24]",
        "mov r14, [rdi + 32]",
        "mov r15, [rdi + 40]",
        "mov rsp, [rdi + 48]",
        "mov rax, rsi",
        "test eax, eax",
        "jnz 2f",
        "mov eax, 1",
        "2:",
        "jmp qword ptr [rdi + 56]",
    );
}

pub unsafe fn has_active_handler() -> bool {
    unsafe { HANDLER_DEPTH > 0 }
}

pub unsafe fn raise_value(err: u64) -> ! {
    unsafe {
        if HANDLER_DEPTH > 0 {
            let idx = HANDLER_DEPTH - 1;
            let frame = (&raw mut HANDLERS).cast::<HandlerFrame>().add(idx);
            (*frame).err_val = err;
            HANDLER_DEPTH = idx;
            gc::root_restore((*frame).root_mark);
            longjmp_raw(&raw const (*frame).jmp, 1);
        }
        crate::stdlib::fatal_uncaught_error(err);
    }
}

#[inline(never)]
pub unsafe fn run_protected(
    callee: u64,
    nargs: usize,
    args: *const u64,
    out_err: *mut u64,
) -> (bool, u64) {
    unsafe {
        if HANDLER_DEPTH >= ERR_HANDLER_CAP {
            crate::stdlib::fatal_uncaught_error(callee);
        }
        let idx = HANDLER_DEPTH;
        let frame = (&raw mut HANDLERS).cast::<HandlerFrame>().add(idx);
        (*frame).root_mark = gc::root_mark();
        (*frame).err_val = VAL_NIL;
        HANDLER_DEPTH = idx + 1;
        if setjmp_raw(&raw mut (*frame).jmp) == 0 {
            let res = crate::closure::rt_call(callee, nargs, args);
            HANDLER_DEPTH = idx;
            (true, res)
        } else {
            *out_err = core::ptr::read_volatile(&raw const (*frame).err_val);
            (false, VAL_NIL)
        }
    }
}
