//! The routines around a Wasm function's rows (AArch64): the AArch64 twin of `wasm_entry.rs`, with
//! the same symbols (`entry_wasm`, `leave_wasm_word`, `leave_wasm_void`, `leave_wasm_trap`), the same
//! `WasmEntry` ABI and the same frame layout. Naked functions: their bytes are exactly the assembly
//! below, copied and patched like any stencil (`entry_*` may `bl` the first row and `ret`, `leave_*`
//! may `ret`; `build/transfer.rs` allows nothing else to them).
//!
//! Entry ABI (AAPCS64, `extern "C"`): x0 = context, x1 = memory base, x2 = memory length, x3 = the
//! arguments, x4 = the result pointer; the status is returned in w0 (`WasmEntry`).
//!
//! The entry checks the context's first word (the stack limit) against `sp` before it touches the
//! stack, and returns `CallStackExhausted`'s status if the call would pass it, as `wasm_entry.rs`
//! does. It saves x19-x30 and d8-d15 (the rows are `preserve_none`, which has no callee-saved
//! registers, so every row may clobber them), reserves the frame (hole 0: its bytes, a multiple of 16
//! so `sp` stays 16-byte aligned; `wasm_stitch.rs` `frame_bytes` supplies it), and fills the frame:
//! word 0 the result pointer, word 1 the memory base, word 2 the memory length (`FRAME_HEADER_WORDS`
//! = 3), then the arguments (hole 1: their count) at the first parameter's frame offset (hole 3),
//! then zeroed words (hole 2: their count), as the interpreter's frame starts them.
//!
//! The rows run with the row convention of `stencils/rows.rs` on AArch64: frame in x0, context in
//! x1, pinned ints x2..x5 (p0 = x2 the status, p1 = x3 the memory base, p2 = x4 the memory length,
//! p3 = x5), pinned doubles d0..d7. The entry passes the frame as sp, the context, the memory base
//! and length; p0, p3 and the doubles are not set, as on x86-64. A leave returns to the entry's
//! `bl` with the status in w0.
//!
//! Hole loads are the four `movz`/`movk` groups of a 64-bit value (`words.rs` `hole_word!`, the
//! ELF form). Mach-O has no `MOVW` relocation, so this file is built for ELF targets only
//! (`rows.rs` cfg `not(target_vendor = "apple")`); a Mach-O form needs the literal-pool load
//! (`ldr` over a `.quad` of the hole, class `ABS64`) in place of each `movz`/`movk` group.

use crate::words::HOLE_V0;

unsafe extern "C" {
    static HOLE_NEXT: u8;
    static HOLE_V1: u8;
    static HOLE_V2: u8;
    static HOLE_V3: u8;
}

use super::EXHAUSTED;
/// `movz` takes 16 bits, so the status must fit them.
const _: () = assert!(EXHAUSTED <= 0xffff);

/// Bytes the entry saves below its caller's `sp`: x29, x30 (the pre-indexed pair, at offset 0),
/// x19-x28 and d8-d15, 160 in all, a multiple of 16 so the frame above it stays aligned.
const SAVED: usize = 160;

/// The stack limit check (the context's first word: unsigned `sp >= limit` proceeds), then the save of
/// the link and frame registers and the callee-saved registers the rows clobber (shared by the entry).
macro_rules! wasm_entry_a64_save {
    () => {
        concat!(
            "ldr x9, [x0]\n",
            "cmp sp, x9\n",
            "b.hs 2f\n",
            "movz w0, #{exhausted}\n",
            "ret\n",
            "2:\n",
            "stp x29, x30, [sp, #-{saved}]!\n",
            "stp x19, x20, [sp, #16]\n",
            "stp x21, x22, [sp, #32]\n",
            "stp x23, x24, [sp, #48]\n",
            "stp x25, x26, [sp, #64]\n",
            "stp x27, x28, [sp, #80]\n",
            "stp d8, d9, [sp, #96]\n",
            "stp d10, d11, [sp, #112]\n",
            "stp d12, d13, [sp, #128]\n",
            "stp d14, d15, [sp, #144]",
        )
    };
}

/// Reserves the frame (hole 0, a multiple of 16) and writes its header: the result pointer, the memory
/// base and the memory length.
macro_rules! wasm_entry_a64_frame {
    () => {
        concat!(
            "movz x9, #:abs_g3:{frame}\n",
            "movk x9, #:abs_g2_nc:{frame}\n",
            "movk x9, #:abs_g1_nc:{frame}\n",
            "movk x9, #:abs_g0_nc:{frame}\n",
            "sub sp, sp, x9\n",
            "str x4, [sp]\n",
            "stp x1, x2, [sp, #8]",
        )
    };
}

/// The arguments (hole 1 words) at the first parameter's offset (hole 3), then the registers after them
/// (hole 2 words), zeroed. `x6` is the first word after the arguments.
macro_rules! wasm_entry_a64_arguments {
    () => {
        concat!(
            "movz x7, #:abs_g3:{first_parameter}\n",
            "movk x7, #:abs_g2_nc:{first_parameter}\n",
            "movk x7, #:abs_g1_nc:{first_parameter}\n",
            "movk x7, #:abs_g0_nc:{first_parameter}\n",
            "add x6, sp, x7\n",
            "mov x5, x3\n",
            "movz x8, #:abs_g3:{count}\n",
            "movk x8, #:abs_g2_nc:{count}\n",
            "movk x8, #:abs_g1_nc:{count}\n",
            "movk x8, #:abs_g0_nc:{count}\n",
            "3:\n",
            "cbz x8, 4f\n",
            "ldr x9, [x5], #8\n",
            "str x9, [x6], #8\n",
            "sub x8, x8, #1\n",
            "b 3b\n",
            "4:\n",
            "movz x8, #:abs_g3:{rest}\n",
            "movk x8, #:abs_g2_nc:{rest}\n",
            "movk x8, #:abs_g1_nc:{rest}\n",
            "movk x8, #:abs_g0_nc:{rest}\n",
            "5:\n",
            "cbz x8, 6f\n",
            "str xzr, [x6], #8\n",
            "sub x8, x8, #1\n",
            "b 5b\n",
            "6:",
        )
    };
}

/// The first row's arguments (frame, context, p1 = memory base, p2 = memory length), then the call.
macro_rules! wasm_entry_a64_call {
    () => {
        concat!(
            "mov x9, x0\n",
            "mov x10, x1\n",
            "mov x11, x2\n",
            "mov x0, sp\n",
            "mov x1, x9\n",
            "mov x3, x10\n",
            "mov x4, x11\n",
            "bl {first}",
        )
    };
}

/// The leave returned with its status in w0: releases the frame and restores the saved registers.
macro_rules! wasm_entry_a64_release {
    () => {
        concat!(
            "movz x9, #:abs_g3:{frame}\n",
            "movk x9, #:abs_g2_nc:{frame}\n",
            "movk x9, #:abs_g1_nc:{frame}\n",
            "movk x9, #:abs_g0_nc:{frame}\n",
            "add sp, sp, x9\n",
            "ldp d14, d15, [sp, #144]\n",
            "ldp d12, d13, [sp, #128]\n",
            "ldp d10, d11, [sp, #112]\n",
            "ldp d8, d9, [sp, #96]\n",
            "ldp x27, x28, [sp, #80]\n",
            "ldp x25, x26, [sp, #64]\n",
            "ldp x23, x24, [sp, #48]\n",
            "ldp x21, x22, [sp, #32]\n",
            "ldp x19, x20, [sp, #16]\n",
            "ldp x29, x30, [sp], #{saved}\n",
            "ret",
        )
    };
}

/// Enters the function: stack limit check, frame, arguments, then the first row.
#[unsafe(naked)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn entry_wasm() {
    core::arch::naked_asm!(
        wasm_entry_a64_save!(),
        wasm_entry_a64_frame!(),
        wasm_entry_a64_arguments!(),
        wasm_entry_a64_call!(),
        wasm_entry_a64_release!(),
        frame = sym HOLE_V0,
        count = sym HOLE_V1,
        rest = sym HOLE_V2,
        first_parameter = sym HOLE_V3,
        exhausted = const EXHAUSTED,
        saved = const SAVED,
        first = sym HOLE_NEXT,
    )
}

/// Returns the frame word at byte offset hole 0 through the result pointer, status 0.
#[unsafe(naked)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn leave_wasm_word() {
    core::arch::naked_asm!(
        // x0 is the frame: a row passes its frame in x0 to the next row, and so does the leave.
        "movz x9, #:abs_g3:{slot}",
        "movk x9, #:abs_g2_nc:{slot}",
        "movk x9, #:abs_g1_nc:{slot}",
        "movk x9, #:abs_g0_nc:{slot}",
        "ldr x10, [x0, x9]",
        "ldr x9, [x0]",
        "str x10, [x9]",
        "mov w0, #0",
        "ret",
        slot = sym HOLE_V0,
    )
}

/// Returns no result, status 0.
#[unsafe(naked)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn leave_wasm_void() {
    core::arch::naked_asm!("mov w0, #0", "ret")
}

/// Returns the status a trapping row left in the first pin (p0 = x2).
#[unsafe(naked)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn leave_wasm_trap() {
    core::arch::naked_asm!("mov w0, w2", "ret")
}
