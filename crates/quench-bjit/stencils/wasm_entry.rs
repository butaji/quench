//! The routines around a Wasm function's rows (x86-64): the entry, which takes the u-jit's
//! `WasmEntry` ABI (rdi = context, rsi = memory base, rdx = memory length, rcx = arguments,
//! r8 = result) and returns the status in eax, and the leave routines its rows end in.
//!
//! The entry saves the callee-saved registers, reserves the function's frame on the native stack
//! (hole 0: its bytes, 8 more than a multiple of 16, so the call to the first row is aligned),
//! puts the result pointer, the memory base and its length in the frame's header words, and copies the arguments (hole 1: their
//! count) into the registers the parameters are (hole 3: the first one's frame offset, past
//! the instance bindings), and zeroes the registers after them (hole 2: their count), as the
//! interpreter's frame starts them. The rows run with the
//! frame in r12, the context in r13, the memory base in r15 and its length in rdi (the second
//! and third pins of the row convention); a leave returns to the entry with the status in eax.

use crate::words::HOLE_V0;

unsafe extern "C" {
    static HOLE_NEXT: u8;
    static HOLE_V1: u8;
    static HOLE_V2: u8;
    static HOLE_V3: u8;
}

use super::EXHAUSTED;

/// The entry's stack-limit check, its callee-saved pushes, the frame's reservation and header words,
/// and the first parameter's address (`rdi`) before the arguments are copied (shared by every entry).
macro_rules! wasm_entry_prologue {
    () => {
        concat!(
            "cmp rsp, [rdi]\n",
            "jae 2f\n",
            "mov eax, {exhausted}\n",
            "ret\n",
            "2:\n",
            "push rbp\n",
            "push rbx\n",
            "push r12\n",
            "push r13\n",
            "push r14\n",
            "push r15\n",
            "movabs rax, offset {frame}\n",
            "sub rsp, rax\n",
            "mov r12, rsp\n",
            "mov r13, rdi\n",
            "mov r15, rsi\n",
            "mov rbx, rdx\n",
            "mov [r12], r8\n",
            "mov [r12 + 8], rsi\n",
            "mov [r12 + 16], rdx\n",
            "movabs rdi, offset {first_parameter}\n",
            "add rdi, r12",
        )
    };
}

/// The entry's exit after the first row returns: the frame released, the callee-saved registers
/// restored, and the status left in eax (shared by every entry).
macro_rules! wasm_entry_epilogue {
    () => {
        concat!(
            "movabs rcx, offset {frame}\n",
            "add rsp, rcx\n",
            "pop r15\n",
            "pop r14\n",
            "pop r13\n",
            "pop r12\n",
            "pop rbx\n",
            "pop rbp\n",
            "ret",
        )
    };
}

/// Enters the function: frame, arguments, then the first row.
#[unsafe(naked)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn entry_wasm() {
    core::arch::naked_asm!(
        wasm_entry_prologue!(),
        "mov rsi, rcx",
        "movabs rcx, offset {count}",
        "rep movsq",
        "xor eax, eax",
        "movabs rcx, offset {rest}",
        "rep stosq",
        "mov rdi, rbx",
        "call {first}",
        wasm_entry_epilogue!(),
        frame = sym HOLE_V0,
        count = sym HOLE_V1,
        rest = sym HOLE_V2,
        first_parameter = sym HOLE_V3,
        exhausted = const EXHAUSTED,
        first = sym HOLE_NEXT,
    )
}

/// An entry specialized to its parameter count: the arguments are copied by `$copy` (one `mov`
/// pair each, from the arguments in rcx to the frame at rdi), not `rep movsq`. `zeroed` zeroes
/// the `rest` registers after them with `rep stosq`, from `$bytes` past the first parameter;
/// `flat` has none to zero, so it takes no `rest` hole. Otherwise identical to `entry_wasm`.
macro_rules! entry_variant {
    ($name:ident, zeroed, $bytes:literal, [$($copy:literal),*]) => {
        #[unsafe(naked)]
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn $name() {
            core::arch::naked_asm!(
                wasm_entry_prologue!(),
                $($copy,)*
                "add rdi, {bytes}",
                "xor eax, eax",
                "movabs rcx, offset {rest}",
                "rep stosq",
                "mov rdi, rbx",
                "call {first}",
                wasm_entry_epilogue!(),
                frame = sym HOLE_V0,
                rest = sym HOLE_V2,
                first_parameter = sym HOLE_V3,
                bytes = const $bytes,
                exhausted = const EXHAUSTED,
                first = sym HOLE_NEXT,
            )
        }
    };
    ($name:ident, flat, [$($copy:literal),*]) => {
        #[unsafe(naked)]
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn $name() {
            core::arch::naked_asm!(
                wasm_entry_prologue!(),
                $($copy,)*
                "mov rdi, rbx",
                "call {first}",
                wasm_entry_epilogue!(),
                frame = sym HOLE_V0,
                first_parameter = sym HOLE_V3,
                exhausted = const EXHAUSTED,
                first = sym HOLE_NEXT,
            )
        }
    };
}

// The variants the stitcher picks by parameter count (`wasm_stitch.rs` `entry_stencil`): `_pN`
// zeroes the registers after the arguments, `_pN_nz` (no registers after them) does not.
entry_variant!(entry_wasm_p0, zeroed, 0, []);
entry_variant!(
    entry_wasm_p1,
    zeroed,
    8,
    ["mov rax, [rcx]", "mov [rdi], rax"]
);
entry_variant!(
    entry_wasm_p2,
    zeroed,
    16,
    [
        "mov rax, [rcx]",
        "mov [rdi], rax",
        "mov rax, [rcx + 8]",
        "mov [rdi + 8], rax"
    ]
);
entry_variant!(
    entry_wasm_p3,
    zeroed,
    24,
    [
        "mov rax, [rcx]",
        "mov [rdi], rax",
        "mov rax, [rcx + 8]",
        "mov [rdi + 8], rax",
        "mov rax, [rcx + 16]",
        "mov [rdi + 16], rax"
    ]
);
entry_variant!(
    entry_wasm_p4,
    zeroed,
    32,
    [
        "mov rax, [rcx]",
        "mov [rdi], rax",
        "mov rax, [rcx + 8]",
        "mov [rdi + 8], rax",
        "mov rax, [rcx + 16]",
        "mov [rdi + 16], rax",
        "mov rax, [rcx + 24]",
        "mov [rdi + 24], rax"
    ]
);
entry_variant!(entry_wasm_p0_nz, flat, []);
entry_variant!(entry_wasm_p1_nz, flat, ["mov rax, [rcx]", "mov [rdi], rax"]);
entry_variant!(
    entry_wasm_p2_nz,
    flat,
    [
        "mov rax, [rcx]",
        "mov [rdi], rax",
        "mov rax, [rcx + 8]",
        "mov [rdi + 8], rax"
    ]
);
entry_variant!(
    entry_wasm_p3_nz,
    flat,
    [
        "mov rax, [rcx]",
        "mov [rdi], rax",
        "mov rax, [rcx + 8]",
        "mov [rdi + 8], rax",
        "mov rax, [rcx + 16]",
        "mov [rdi + 16], rax"
    ]
);
entry_variant!(
    entry_wasm_p4_nz,
    flat,
    [
        "mov rax, [rcx]",
        "mov [rdi], rax",
        "mov rax, [rcx + 8]",
        "mov [rdi + 8], rax",
        "mov rax, [rcx + 16]",
        "mov [rdi + 16], rax",
        "mov rax, [rcx + 24]",
        "mov [rdi + 24], rax"
    ]
);

/// Returns the frame word at byte offset hole 0 through the result pointer, status 0.
#[unsafe(naked)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn leave_wasm_word() {
    core::arch::naked_asm!(
        "movabs rcx, offset {slot}",
        "mov rax, [r12 + rcx]",
        "mov rcx, [r12]",
        "mov [rcx], rax",
        "xor eax, eax",
        "ret",
        slot = sym HOLE_V0,
    )
}

/// Returns no result, status 0.
#[unsafe(naked)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn leave_wasm_void() {
    core::arch::naked_asm!("xor eax, eax", "ret")
}

/// Returns the status a trapping row left in the first pin (r14).
#[unsafe(naked)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn leave_wasm_trap() {
    core::arch::naked_asm!("mov eax, r14d", "ret")
}
