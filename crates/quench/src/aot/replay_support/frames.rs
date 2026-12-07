//! The residual frames a collection reads (`collector`). Every collecting edge row (`lower::Edge::collects`) is
//! entered through a stub that records the call: its return address into the residual code and the caller's frame
//! pointer, then jumps to the row. A collection starts only inside such a row, so the record names the innermost
//! residual frame, and the frame records lead from there to the entry's frame. At each frame's call site the site
//! table (`unwind::Table::roots`) names the frame slots that hold live words (Cranelift's stack maps), so the marking
//! reads exactly those. No collecting row takes an object among its arguments, so none is held only in a register.

/// The call the latest collecting edge row was entered by: the return address and the frame pointer.
pub(super) static mut CALL: [usize; 2] = [0; 2];

/// The stubs: each named for its collecting edge row, recording the call into `CALL` and going on to the row's code.
macro_rules! recorded {
    ($($stub:ident => $row:path),* $(,)?) => {$(
        #[cfg(target_arch = "x86_64")]
        #[unsafe(naked)]
        #[unsafe(no_mangle)]
        pub(super) unsafe extern "C" fn $stub() {
            core::arch::naked_asm!(
                "mov r11, [rsp]",
                "mov [rip + {call}], r11",
                "mov [rip + {call} + 8], rbp",
                "jmp {row}",
                call = sym CALL,
                row = sym $row,
            )
        }

        #[cfg(all(target_arch = "aarch64", target_vendor = "apple"))]
        #[unsafe(naked)]
        #[unsafe(no_mangle)]
        pub(super) unsafe extern "C" fn $stub() {
            core::arch::naked_asm!(
                "adrp x16, {call}@PAGE",
                "add x16, x16, {call}@PAGEOFF",
                "stp x30, x29, [x16]",
                "b {row}",
                call = sym CALL,
                row = sym $row,
            )
        }

        #[cfg(all(target_arch = "aarch64", not(target_vendor = "apple")))]
        #[unsafe(naked)]
        #[unsafe(no_mangle)]
        pub(super) unsafe extern "C" fn $stub() {
            core::arch::naked_asm!(
                "adrp x16, {call}",
                "add x16, x16, :lo12:{call}",
                "stp x30, x29, [x16]",
                "b {row}",
                call = sym CALL,
                row = sym $row,
            )
        }
    )*};
}

recorded! {
    quench_arena_allocate => super::arena::arena_allocate,
    quench_error_record => super::edges::error_record,
    quench_number_fixed => super::edges::number_fixed,
    quench_number_precision => super::edges::number_precision,
    quench_number_radix => super::edges::number_radix,
    quench_text_string => super::edges::text_string,
}

/// The preserving allocation edge row's stub (`lower::PRESERVING`): it records the call as `recorded!`'s stubs do, and keeps every
/// register but the result, so the residual caller's values stay in registers across the row's cold call (Cranelift's
/// `preserve_all` convention). The call-clobbered registers are saved around the row, the vector ones whole.
#[cfg(target_arch = "x86_64")]
#[unsafe(naked)]
#[unsafe(no_mangle)]
pub(super) unsafe extern "C" fn quench_arena_allocate_preserving() {
    // Eight pushes leave the stack as the call found it, eight bytes past a 16-byte boundary; the vector area's extra
    // eight bytes align it for the row's call.
    core::arch::naked_asm!(
        "push r11",
        "mov r11, [rsp + 8]",
        "mov [rip + {call}], r11",
        "mov [rip + {call} + 8], rbp",
        "push rcx", "push rdx", "push rsi", "push rdi", "push r8", "push r9", "push r10",
        "sub rsp, 264",
        "movdqu [rsp], xmm0", "movdqu [rsp + 16], xmm1", "movdqu [rsp + 32], xmm2", "movdqu [rsp + 48], xmm3",
        "movdqu [rsp + 64], xmm4", "movdqu [rsp + 80], xmm5", "movdqu [rsp + 96], xmm6", "movdqu [rsp + 112], xmm7",
        "movdqu [rsp + 128], xmm8", "movdqu [rsp + 144], xmm9", "movdqu [rsp + 160], xmm10",
        "movdqu [rsp + 176], xmm11", "movdqu [rsp + 192], xmm12", "movdqu [rsp + 208], xmm13",
        "movdqu [rsp + 224], xmm14", "movdqu [rsp + 240], xmm15",
        "call {row}",
        "movdqu xmm0, [rsp]", "movdqu xmm1, [rsp + 16]", "movdqu xmm2, [rsp + 32]", "movdqu xmm3, [rsp + 48]",
        "movdqu xmm4, [rsp + 64]", "movdqu xmm5, [rsp + 80]", "movdqu xmm6, [rsp + 96]", "movdqu xmm7, [rsp + 112]",
        "movdqu xmm8, [rsp + 128]", "movdqu xmm9, [rsp + 144]", "movdqu xmm10, [rsp + 160]",
        "movdqu xmm11, [rsp + 176]", "movdqu xmm12, [rsp + 192]", "movdqu xmm13, [rsp + 208]",
        "movdqu xmm14, [rsp + 224]", "movdqu xmm15, [rsp + 240]",
        "add rsp, 264",
        "pop r10", "pop r9", "pop r8", "pop rdi", "pop rsi", "pop rdx", "pop rcx", "pop r11",
        "ret",
        call = sym CALL,
        row = sym super::arena::arena_allocate,
    )
}

/// The aarch64 body of `quench_arena_allocate_preserving`, after the record of `CALL`'s address in x16: saves x1-x18, the link
/// register and every vector register whole (`preserve_all`), calls the row and restores them.
#[cfg(target_arch = "aarch64")]
macro_rules! preserving_body {
    ($($address:literal),*) => {
        core::arch::naked_asm!(
            "stp x16, x17, [sp, #-16]!",
            $($address,)*
            "stp x30, x29, [x16]",
            "stp x1, x2, [sp, #-16]!", "stp x3, x4, [sp, #-16]!", "stp x5, x6, [sp, #-16]!",
            "stp x7, x8, [sp, #-16]!", "stp x9, x10, [sp, #-16]!", "stp x11, x12, [sp, #-16]!",
            "stp x13, x14, [sp, #-16]!", "stp x15, x18, [sp, #-16]!", "stp x30, xzr, [sp, #-16]!",
            "stp q0, q1, [sp, #-32]!", "stp q2, q3, [sp, #-32]!", "stp q4, q5, [sp, #-32]!", "stp q6, q7, [sp, #-32]!",
            "stp q8, q9, [sp, #-32]!", "stp q10, q11, [sp, #-32]!", "stp q12, q13, [sp, #-32]!",
            "stp q14, q15, [sp, #-32]!", "stp q16, q17, [sp, #-32]!", "stp q18, q19, [sp, #-32]!",
            "stp q20, q21, [sp, #-32]!", "stp q22, q23, [sp, #-32]!", "stp q24, q25, [sp, #-32]!",
            "stp q26, q27, [sp, #-32]!", "stp q28, q29, [sp, #-32]!", "stp q30, q31, [sp, #-32]!",
            "bl {row}",
            "ldp q30, q31, [sp], #32", "ldp q28, q29, [sp], #32", "ldp q26, q27, [sp], #32", "ldp q24, q25, [sp], #32",
            "ldp q22, q23, [sp], #32", "ldp q20, q21, [sp], #32", "ldp q18, q19, [sp], #32", "ldp q16, q17, [sp], #32",
            "ldp q14, q15, [sp], #32", "ldp q12, q13, [sp], #32", "ldp q10, q11, [sp], #32", "ldp q8, q9, [sp], #32",
            "ldp q6, q7, [sp], #32", "ldp q4, q5, [sp], #32", "ldp q2, q3, [sp], #32", "ldp q0, q1, [sp], #32",
            "ldp x30, xzr, [sp], #16",
            "ldp x15, x18, [sp], #16", "ldp x13, x14, [sp], #16", "ldp x11, x12, [sp], #16",
            "ldp x9, x10, [sp], #16", "ldp x7, x8, [sp], #16", "ldp x5, x6, [sp], #16",
            "ldp x3, x4, [sp], #16", "ldp x1, x2, [sp], #16",
            "ldp x16, x17, [sp], #16",
            "ret",
            call = sym CALL,
            row = sym super::arena::arena_allocate,
        )
    };
}

#[cfg(all(target_arch = "aarch64", target_vendor = "apple"))]
#[unsafe(naked)]
#[unsafe(no_mangle)]
pub(super) unsafe extern "C" fn quench_arena_allocate_preserving() {
    preserving_body!("adrp x16, {call}@PAGE", "add x16, x16, {call}@PAGEOFF")
}

#[cfg(all(target_arch = "aarch64", not(target_vendor = "apple")))]
#[unsafe(naked)]
#[unsafe(no_mangle)]
pub(super) unsafe extern "C" fn quench_arena_allocate_preserving() {
    preserving_body!("adrp x16, {call}", "add x16, x16, :lo12:{call}")
}

/// The site edge row (`lower::Edge::Sites`): registers the site table and the collector's roots, the entry's frame
/// pointer going as the third argument.
#[cfg(target_arch = "x86_64")]
#[unsafe(naked)]
#[unsafe(no_mangle)]
pub(super) unsafe extern "C" fn quench_sites() {
    core::arch::naked_asm!("mov rdx, rbp", "jmp {row}", row = sym start)
}

#[cfg(target_arch = "aarch64")]
#[unsafe(naked)]
#[unsafe(no_mangle)]
pub(super) unsafe extern "C" fn quench_sites() {
    core::arch::naked_asm!("mov x2, x29", "b {row}", row = sym start)
}

/// Registers the site table `table`, the root table `roots` and the entry's frame `entry` (`quench_sites`).
extern "C" fn start(table: usize, roots: *const usize, entry: usize) {
    super::unwind::register(table);
    super::collector::heap_start(roots, entry);
}

/// Calls `root` with the address of each word the residual frames hold live at the recorded call, from its frame to
/// the entry's (whose frame pointer is `entry`).
///
/// # Safety
/// A collection is running inside a collecting row entered by its stub, and `entry` is the residual entry's frame.
pub(super) unsafe fn each_root(entry: usize, mut root: impl FnMut(usize)) {
    // SAFETY: the caller's contract: the record names a live residual call, whose frames keep their frame records.
    unsafe {
        let call = &*core::ptr::addr_of!(CALL);
        let table = super::unwind::registered();
        let (mut pc, mut fp) = (call[0], call[1]);
        while table.holds(pc) {
            if let Some((frame, bitmap)) = table.roots(pc) {
                let sp = fp - frame;
                for (at, word) in bitmap.iter().enumerate() {
                    let mut bits = *word;
                    while bits != 0 {
                        let slot = at * u32::BITS as usize + bits.trailing_zeros() as usize;
                        root(sp + slot * super::unwind::ROOT_SLOT_BYTES);
                        bits &= bits - 1;
                    }
                }
            }
            if fp == entry || fp == 0 {
                break;
            }
            pc = *(fp as *const usize).add(1);
            fp = *(fp as *const usize);
        }
    }
}
