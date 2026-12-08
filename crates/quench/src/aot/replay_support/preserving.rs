//! The rare edge rows a residual image calls with every register kept (Cranelift's `preserve_all`), through a
//! trampoline each that takes the row's arguments as a frame record behind one pointer (`closed_code::call_site`) and
//! saves what SysV lets the row clobber. A call that clobbers the caller-saved registers, or fixes the registers its
//! arguments pass in, forces the values live across it, a hot loop's whole state where the call sits on the loop's
//! rare path (an array's growth past its length), out of those registers for the loop's every iteration; with nothing
//! clobbered and one register fixed, only the rare path pays, the saves C would put around a cold call.

/// Bytes of SysV's caller-saved vector registers, `xmm0` to `xmm15`, as a trampoline saves them.
const VECTOR_BYTES: usize = 16 * 16;
/// Bytes past the vector registers that align the row's call to 16 bytes: the call into the trampoline leaves the
/// stack at 8 mod 16, the frame pointer's push at 0, the nine general registers' pushes at 8.
const ALIGNMENT_PAD: usize = 8;
/// Bytes of one word of an argument record (`closed_code::RECORD_WORD_BYTES`).
const RECORD_WORD: usize = 8;

/// A trampoline that calls the row `$row` with every register kept: the caller-saved general registers pushed, the
/// vector registers stored below them, the row's arguments loaded from the record `rdi` addresses (word `n` into the
/// row's `n`th argument register, `rdi` last), the row called on an aligned stack, then all restored.
macro_rules! preserving {
    ($trampoline:ident => $row:path; $($load:literal),*) => {
        #[unsafe(no_mangle)]
        #[unsafe(naked)]
        pub extern "C" fn $trampoline() {
            core::arch::naked_asm!(
                "push rbp",
                "mov rbp, rsp",
                "push rax", "push rcx", "push rdx", "push rsi", "push rdi",
                "push r8", "push r9", "push r10", "push r11",
                "sub rsp, {save}",
                "movups [rsp + 0x00], xmm0", "movups [rsp + 0x10], xmm1", "movups [rsp + 0x20], xmm2",
                "movups [rsp + 0x30], xmm3", "movups [rsp + 0x40], xmm4", "movups [rsp + 0x50], xmm5",
                "movups [rsp + 0x60], xmm6", "movups [rsp + 0x70], xmm7", "movups [rsp + 0x80], xmm8",
                "movups [rsp + 0x90], xmm9", "movups [rsp + 0xa0], xmm10", "movups [rsp + 0xb0], xmm11",
                "movups [rsp + 0xc0], xmm12", "movups [rsp + 0xd0], xmm13", "movups [rsp + 0xe0], xmm14",
                "movups [rsp + 0xf0], xmm15",
                $($load,)*
                "mov rdi, [rdi]",
                "call {row}",
                "movups xmm0, [rsp + 0x00]", "movups xmm1, [rsp + 0x10]", "movups xmm2, [rsp + 0x20]",
                "movups xmm3, [rsp + 0x30]", "movups xmm4, [rsp + 0x40]", "movups xmm5, [rsp + 0x50]",
                "movups xmm6, [rsp + 0x60]", "movups xmm7, [rsp + 0x70]", "movups xmm8, [rsp + 0x80]",
                "movups xmm9, [rsp + 0x90]", "movups xmm10, [rsp + 0xa0]", "movups xmm11, [rsp + 0xb0]",
                "movups xmm12, [rsp + 0xc0]", "movups xmm13, [rsp + 0xd0]", "movups xmm14, [rsp + 0xe0]",
                "movups xmm15, [rsp + 0xf0]",
                "add rsp, {save}",
                "pop r11", "pop r10", "pop r9", "pop r8",
                "pop rdi", "pop rsi", "pop rdx", "pop rcx", "pop rax",
                "pop rbp",
                "ret",
                save = const VECTOR_BYTES + ALIGNMENT_PAD,
                word = const RECORD_WORD,
                row = sym $row,
            )
        }
    };
}

preserving!(quench_array_reserve_preserving => super::arena::quench_array_reserve;
    "mov rsi, [rdi + {word}]", "mov rdx, [rdi + 2 * {word}]", "mov rcx, [rdi + 3 * {word}]");
