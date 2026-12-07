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
