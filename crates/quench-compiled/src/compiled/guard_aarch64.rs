//! arm64 Darwin and Linux native-entry recovery. Only owned guard/poll faults are ours.
use super::{ACTIVE_CONTEXT, CallContext, GuardSupport, TERMINATED_STATUS, WasmEntry, trap_status};
#[allow(unused_imports)]
use crate::compiled_ext_traits::*;
use std::sync::OnceLock;

// AAPCS64 preserves x19..x28, fp/lr and the low halves of v8..v15.
const PAIR_BYTES: usize = 2 * size_of::<u64>();
const GENERAL_PAIRS: usize = 5;
const VECTOR_PAIRS: usize = 4;
const GENERAL_BASE: usize = PAIR_BYTES;
const VECTOR_BASE: usize = GENERAL_BASE + GENERAL_PAIRS * PAIR_BYTES;
const FRAME_BYTES: usize = VECTOR_BASE + VECTOR_PAIRS * PAIR_BYTES;

#[unsafe(naked)]
unsafe extern "C" fn trampoline(
    _: *mut CallContext,
    _: u64,
    _: u64,
    _: *const u64,
    _: *mut u64,
    _: WasmEntry,
) -> u32 {
    core::arch::naked_asm!(
        "stp x29, x30, [sp, #-{frame}]!",
        "mov x29, sp",
        "stp x19, x20, [sp, #({gpr}+{pair}*0)]",
        "stp x21, x22, [sp, #({gpr}+{pair}*1)]",
        "stp x23, x24, [sp, #({gpr}+{pair}*2)]",
        "stp x25, x26, [sp, #({gpr}+{pair}*3)]",
        "stp x27, x28, [sp, #({gpr}+{pair}*4)]",
        "stp d8, d9, [sp, #({simd}+{pair}*0)]",
        "stp d10, d11, [sp, #({simd}+{pair}*1)]",
        "stp d12, d13, [sp, #({simd}+{pair}*2)]",
        "stp d14, d15, [sp, #({simd}+{pair}*3)]",
        "mov x9, sp",
        "str x9, [x0, #{saved_stack}]",
        "blr x5",
        "b {resume}",
        frame = const FRAME_BYTES, pair = const PAIR_BYTES,
        gpr = const GENERAL_BASE, simd = const VECTOR_BASE,
        saved_stack = const std::mem::offset_of!(CallContext, head.entry_stack),
        resume = sym resume,
    );
}

#[unsafe(naked)]
unsafe extern "C" fn resume() {
    core::arch::naked_asm!(
        "ldp x19, x20, [sp, #({gpr}+{pair}*0)]",
        "ldp x21, x22, [sp, #({gpr}+{pair}*1)]",
        "ldp x23, x24, [sp, #({gpr}+{pair}*2)]",
        "ldp x25, x26, [sp, #({gpr}+{pair}*3)]",
        "ldp x27, x28, [sp, #({gpr}+{pair}*4)]",
        "ldp d8, d9, [sp, #({simd}+{pair}*0)]",
        "ldp d10, d11, [sp, #({simd}+{pair}*1)]",
        "ldp d12, d13, [sp, #({simd}+{pair}*2)]",
        "ldp d14, d15, [sp, #({simd}+{pair}*3)]",
        "ldp x29, x30, [sp], #{frame}",
        "ret",
        frame = const FRAME_BYTES, pair = const PAIR_BYTES,
        gpr = const GENERAL_BASE, simd = const VECTOR_BASE,
    );
}

#[unsafe(naked)]
unsafe extern "C" fn termination() {
    core::arch::naked_asm!("mov w0, #{status}", "b {resume}",
        status = const TERMINATED_STATUS, resume = sym resume);
}

static PREVIOUS_SEGV: OnceLock<libc::sigaction> = OnceLock::new();
static PREVIOUS_BUS: OnceLock<libc::sigaction> = OnceLock::new();
pub fn support() -> Option<&'static GuardSupport> {
    use quench_stack::lazy::{Block, SharedLazy};

    struct Install;

    impl Block for Install {
        type Source = ();
        type Ready = Option<GuardSupport>;
        type Ctx<'c> = ();
        type Error = std::convert::Infallible;

        fn materialize((): &(), (): ()) -> Result<Self::Ready, Self::Error> {
            Ok(install())
        }
    }

    fn install() -> Option<GuardSupport> {
        // Linux installs with the same SA_NODEFER as the x86-64 guard handler.
        #[cfg(target_os = "macos")]
        let flags = libc::SA_SIGINFO;
        #[cfg(target_os = "linux")]
        let flags = libc::SA_SIGINFO | libc::SA_NODEFER;
        super::install_guard_signals(
            &[
                (libc::SIGSEGV, &PREVIOUS_SEGV),
                (libc::SIGBUS, &PREVIOUS_BUS),
            ],
            fault as *const () as usize,
            flags,
        )?;
        Some(GuardSupport {
            _code: None,
            trampoline,
            landing: resume as *const () as usize,
            termination: termination as *const () as usize,
        })
    }

    static SUPPORT: SharedLazy<Install> = SharedLazy::new(());
    SUPPORT
        .demand(())
        .unwrap_or_else(|never| match *never {})
        .as_ref()
}

extern "C" fn fault(signal: i32, info: *mut libc::siginfo_t, raw_context: *mut libc::c_void) {
    // SAFETY: supplied by the signal ABI.
    if unsafe { resume_fault(info, raw_context) } {
        return;
    }
    let saved = if signal == libc::SIGBUS {
        &PREVIOUS_BUS
    } else {
        &PREVIOUS_SEGV
    };
    let Some(previous) = saved.get() else {
        std::process::abort();
    };
    unsafe {
        super::forward_guard_fault(signal, info, raw_context, previous);
    }
}

pub unsafe fn resume_fault(
    info: *mut libc::siginfo_t,
    raw_context: *mut libc::c_void,
) -> bool {
    let active = ACTIVE_CONTEXT.with(std::cell::Cell::get);
    // SAFETY: the signal ABI supplies these contexts. ACTIVE_CONTEXT is lent only
    // while its native invocation and trampoline's saved stack are live.
    unsafe {
        let address = (*info).si_addr() as usize;
        if !active.is_null()
            && let Some(Some(support)) = SUPPORT.get()
        {
            // The guarded activation, read once through one explicit reference (its fields'
            // comparisons would otherwise take an implicit autoref of a raw dereference).
            let active = &*active;
            if let Some((landing, status)) = fault_landing(support, active, address) {
                land_context(raw_context, active.entry_stack as u64, landing, status);
                return true;
            }
        }
    }
    false
}

/// Where a fault at `address` inside the activation `active` resumes: the termination landing for
/// its poll page, the out-of-bounds trap landing for its guard region, and none elsewhere.
fn fault_landing(
    support: &GuardSupport,
    active: &CallContext,
    address: usize,
) -> Option<(usize, Option<u64>)> {
    if active.poll_start <= address && address < active.poll_end {
        Some((support.termination, None))
    } else if active.guard_start <= address && address < active.guard_end {
        Some((
            support.landing,
            Some(trap_status(quench_runtime::WasmTrap::OutOfBoundsMemory) as u64),
        ))
    } else {
        None
    }
}

/// Makes the interrupted context continue at `landing` on the stack `stack`, with `status` in the
/// first argument register where given.
///
/// # Safety
/// `raw_context` is the `ucontext_t` the signal ABI supplied to the fault handler.
unsafe fn land_context(
    raw_context: *mut libc::c_void,
    stack: u64,
    landing: usize,
    status: Option<u64>,
) {
    // SAFETY: the caller's contract makes the context a live, writable `ucontext_t`.
    let context = unsafe { &mut *raw_context.cast::<libc::ucontext_t>() };
    #[cfg(target_os = "macos")]
    {
        let registers = unsafe { &mut (*context.uc_mcontext).__ss };
        registers.__sp = stack;
        registers.__pc = landing as u64;
        if let Some(status) = status {
            registers.__x[0] = status;
        }
    }
    #[cfg(target_os = "linux")]
    {
        let registers = &mut context.uc_mcontext;
        registers.sp = stack;
        registers.pc = landing as u64;
        if let Some(status) = status {
            registers.regs[0] = status;
        }
    }
}

