//! Native guard setup: the signal handlers that turn a guard fault in compiled code into its status, the guard trampoline, and the poll-page probes that read the execution interrupt.

use super::*;

/// Enters compiled code: (context, base, length, arguments, result, entry)
/// -> status. It saves the caller's callee-saved registers, records its
/// stack pointer in the context, and calls `entry`; a guard fault resumes at
/// its landing, which returns the out-of-bounds status through the same
/// epilogue.
pub(super) type Trampoline =
    unsafe extern "C" fn(*mut CallContext, u64, u64, *const u64, *mut u64, WasmEntry) -> u32;

/// The trampoline and its landing, once the fault handler is installed.
pub(super) struct GuardSupport {
    pub(super) _code: Option<CodeMemory>,
    pub(super) trampoline: Trampoline,
    #[cfg(any(
        all(target_arch = "x86_64", target_os = "linux"),
        all(target_arch = "aarch64", target_os = "linux"),
        all(target_arch = "aarch64", target_os = "macos")
    ))]
    pub(super) landing: usize,
    /// Where a fault on the poll page resumes: the terminated status.
    #[cfg(any(
        all(target_arch = "x86_64", target_os = "linux"),
        all(target_arch = "aarch64", target_os = "linux"),
        all(target_arch = "aarch64", target_os = "macos")
    ))]
    pub(super) termination: usize,
}

// SAFETY: immutable executable code, shared by every thread.
unsafe impl Send for GuardSupport {}
unsafe impl Sync for GuardSupport {}

/// The status a guard fault on linear memory returns (`WasmTrap::OutOfBoundsMemory`), which the
/// trampoline's landing loads; set once before the fault handler is installed (`guard_support`).
#[cfg(all(target_arch = "x86_64", target_os = "linux"))]
pub(super) static GUARD_OUT_OF_BOUNDS_STATUS: std::sync::atomic::AtomicU32 =
    std::sync::atomic::AtomicU32::new(0);

// The x86-64 System V guard trampoline, assembled by the toolchain (no hand-typed machine code):
// it saves the callee-saved registers, publishes the entry stack in the context, and calls the
// compiled entry in `r9`. A guard fault resumes at `quench_guard_landing` (the out-of-bounds status)
// or `quench_guard_termination` (the terminated status), which both return through the epilogue.
#[cfg(all(target_arch = "x86_64", target_os = "linux"))]
std::arch::global_asm!(
    ".pushsection .text.quench_guard_trampoline,\"ax\",@progbits",
    ".p2align 4",
    ".globl quench_guard_trampoline",
    ".hidden quench_guard_trampoline",
    ".globl quench_guard_landing",
    ".hidden quench_guard_landing",
    ".globl quench_guard_termination",
    ".hidden quench_guard_termination",
    "quench_guard_trampoline:",
    "push rbp",
    "mov rbp, rsp",
    "push rbx",
    "push r12",
    "push r13",
    "push r14",
    "push r15",
    // Keeps the call aligned.
    "sub rsp, 8",
    "mov qword ptr [rdi + {entry_stack}], rsp",
    "call r9",
    "2:",
    "add rsp, 8",
    "pop r15",
    "pop r14",
    "pop r13",
    "pop r12",
    "pop rbx",
    "pop rbp",
    "ret",
    "quench_guard_landing:",
    "mov eax, dword ptr [rip + {out_of_bounds}]",
    "jmp 2b",
    "quench_guard_termination:",
    "mov eax, {terminated}",
    "jmp 2b",
    "int3",
    ".popsection",
    entry_stack = const std::mem::offset_of!(CallContext, head.entry_stack),
    out_of_bounds = sym GUARD_OUT_OF_BOUNDS_STATUS,
    terminated = const TERMINATED_STATUS as u32,
);

#[cfg(all(target_arch = "x86_64", target_os = "linux"))]
unsafe extern "C" {
    fn quench_guard_trampoline();
    fn quench_guard_landing();
    fn quench_guard_termination();
}

#[cfg(all(target_arch = "x86_64", target_os = "linux"))]
pub(super) static PREVIOUS_SEGV: std::sync::OnceLock<libc::sigaction> = std::sync::OnceLock::new();

/// Installs `handler` for `signal`, saving its previous disposition in `saved`; whether it installed.
#[cfg(any(
    all(target_arch = "x86_64", target_os = "linux"),
    all(target_arch = "aarch64", target_os = "linux"),
    all(target_arch = "aarch64", target_os = "macos")
))]
fn install_signal(
    signal: i32,
    saved: &std::sync::OnceLock<libc::sigaction>,
    handler: usize,
    flags: i32,
) -> bool {
    // SAFETY: sigaction supplies a complete old disposition before we publish
    // ours. Installation owns this one-time process lifecycle transition.
    unsafe {
        let mut previous: libc::sigaction = std::mem::zeroed();
        if libc::sigaction(signal, std::ptr::null(), &mut previous) != 0
            || saved.set(previous).is_err()
        {
            false
        } else {
            let mut action: libc::sigaction = std::mem::zeroed();
            action.sa_sigaction = handler;
            action.sa_flags = flags;
            libc::sigemptyset(&mut action.sa_mask);
            libc::sigaction(signal, &action, std::ptr::null_mut()) == 0
        }
    }
}

/// Publish forwarding before a handler can run; revoke partial installations.
#[cfg(any(
    all(target_arch = "x86_64", target_os = "linux"),
    all(target_arch = "aarch64", target_os = "linux"),
    all(target_arch = "aarch64", target_os = "macos")
))]
pub(super) fn install_guard_signals(
    signals: &[(i32, &std::sync::OnceLock<libc::sigaction>)],
    handler: usize,
    flags: i32,
) -> Option<()> {
    for (index, (signal, saved)) in signals.iter().enumerate() {
        let installed = install_signal(*signal, saved, handler, flags);
        if !installed {
            for (signal, saved) in &signals[..index] {
                // SAFETY: each earlier entry was installed above; restore its owner.
                if unsafe { libc::sigaction(*signal, saved.get().unwrap(), std::ptr::null_mut()) }
                    != 0
                {
                    std::process::abort();
                }
            }
            return None;
        }
    }
    Some(())
}

#[cfg(any(
    all(target_arch = "x86_64", target_os = "linux"),
    all(target_arch = "aarch64", target_os = "linux"),
    all(target_arch = "aarch64", target_os = "macos")
))]
pub(super) unsafe fn forward_guard_fault(
    signal: i32,
    info: *mut libc::siginfo_t,
    context: *mut libc::c_void,
    previous: &libc::sigaction,
) {
    // SAFETY: forwarding the original signal ABI to its published disposition.
    unsafe {
        match previous.sa_sigaction {
            libc::SIG_IGN => {}
            libc::SIG_DFL => {
                libc::sigaction(signal, previous, std::ptr::null_mut());
                libc::raise(signal);
            }
            handler if previous.sa_flags & libc::SA_SIGINFO != 0 => {
                std::mem::transmute::<
                    usize,
                    extern "C" fn(i32, *mut libc::siginfo_t, *mut libc::c_void),
                >(handler)(signal, info, context);
            }
            handler => {
                std::mem::transmute::<usize, extern "C" fn(i32)>(handler)(signal);
            }
        }
    }
}

/// The guard support of this host, installing the fault handler on first
/// use; `None` where guard faults cannot be resumed.
#[cfg(all(target_arch = "x86_64", target_os = "linux"))]
pub(super) fn guard_support() -> Option<&'static GuardSupport> {
    use quench_stack::lazy::{Block, SharedLazy};

    struct Install;

    impl Block for Install {
        type Source = ();
        type Ready = Option<GuardSupport>;
        type Ctx<'c> = ();
        type Error = std::convert::Infallible;

        fn materialize((): &(), (): ()) -> Result<Self::Ready, Self::Error> {
            GUARD_OUT_OF_BOUNDS_STATUS.store(
                trap_status(quench_runtime::WasmTrap::OutOfBoundsMemory) as u32,
                std::sync::atomic::Ordering::Release,
            );
            Ok(install())
        }
    }

    fn install() -> Option<GuardSupport> {
        // SAFETY: the assembled trampoline implements `Trampoline` for this ABI.
        let trampoline = unsafe {
            std::mem::transmute::<unsafe extern "C" fn(), Trampoline>(quench_guard_trampoline)
        };
        let landing = quench_guard_landing as *const () as usize;
        let termination = quench_guard_termination as *const () as usize;
        install_guard_signals(
            &[(libc::SIGSEGV, &PREVIOUS_SEGV)],
            guard_fault as *const () as usize,
            libc::SA_SIGINFO | libc::SA_NODEFER,
        )?;
        Some(GuardSupport {
            _code: None,
            trampoline,
            landing,
            termination,
        })
    }

    static SUPPORT: SharedLazy<Install> = SharedLazy::new(());
    SUPPORT
        .demand(())
        .unwrap_or_else(|never| match *never {})
        .as_ref()
}

#[cfg(any(
    all(target_arch = "aarch64", target_os = "linux"),
    all(target_arch = "aarch64", target_os = "macos")
))]
pub(super) fn guard_support() -> Option<&'static GuardSupport> {
    guard_aarch64::support()
}

#[cfg(not(any(
    all(target_arch = "x86_64", target_os = "linux"),
    all(target_arch = "aarch64", target_os = "linux"),
    all(target_arch = "aarch64", target_os = "macos")
)))]
pub(super) fn guard_support() -> Option<&'static GuardSupport> {
    None
}

pub(super) fn guard_trampoline() -> Option<Trampoline> {
    guard_support().map(|support| support.trampoline)
}

/// Where compiled code polls for termination: the VM's poll page when every entry runs
/// through the fault-resuming trampoline, else nowhere, and code checks the context's
/// interrupt flag.
#[quench_macros::test_visible]
pub(super) fn poll_address(
    interrupt: &quench_runtime::execution_interrupt::ExecutionInterrupt,
) -> Option<i64> {
    guard_support()
        .and_then(|_| interrupt.poll_page())
        .map(|(start, _)| start as i64)
}

/// Runs compiled Wasm `entry` through the host trampoline, which can return from guard or
/// poll faults.
///
/// # Safety
/// `entry` is compiled code for the `WasmEntry` signature, and `context`, `arguments` and
/// `out` are what it reads and writes for the call's duration.
pub(super) unsafe fn enter_wasm(
    context: &mut CallContext,
    base: u64,
    length: u64,
    arguments: *const u64,
    out: *mut u64,
    entry: WasmEntry,
) -> u32 {
    // SAFETY: as the caller promises; the trampoline saves the caller's registers and records
    // where a fault resumes.
    let context: *mut CallContext = context;
    unsafe {
        enter_compiled(context, |trampoline| match trampoline {
            Some(trampoline) => trampoline(context, base, length, arguments, out, entry),
            None => entry(context, base, length, arguments, out),
        })
    }
}

struct RootsGuard {
    roots: *mut NativeRoots,
    depth: Option<u64>,
}

impl Drop for RootsGuard {
    fn drop(&mut self) {
        if let Some(depth) = self.depth {
            // SAFETY: a context with roots is a Wasm entry's, whose VM outlives the call.
            unsafe { (*self.roots).set_depth(depth) };
        }
    }
}

struct ActiveContextGuard(*mut CallContext);

impl Drop for ActiveContextGuard {
    fn drop(&mut self) {
        let _ = ACTIVE_CONTEXT.try_with(|active| active.set(self.0));
    }
}

/// The one way into compiled code, whatever its ABI (`enter_wasm`, `lane_body_abi::enter_body`):
/// `call` runs the entry through the fault-resuming trampoline where there is one, with
/// `context` the active one, and a fault's unreturned native frames give back the roots they
/// held (`NativeRoots`).
///
/// # Safety
/// `call` must enter compiled code of the ABI it types the trampoline with, under `context`.
pub unsafe fn enter_compiled<R>(
    context: *mut CallContext,
    call: impl FnOnce(Option<Trampoline>) -> R,
) -> R {
    // SAFETY: the caller's context outlives the call.
    let roots = unsafe { (*context).native_roots };
    // SAFETY: a context with roots is a Wasm entry's, whose VM outlives the call.
    let depth = (!roots.is_null()).then(|| unsafe { (*roots).depth() });
    let _roots_guard = RootsGuard { roots, depth };
    match guard_trampoline() {
        Some(trampoline) => {
            let outer = ACTIVE_CONTEXT.with(|active| active.replace(context));
            let _active_guard = ActiveContextGuard(outer);
            call(Some(trampoline))
        }
        None => call(None),
    }
}

/// The poll page compiled code faults on to stop for `interrupt`: only where the guard
/// trampoline can resume the fault.
pub(super) fn native_poll_page(
    interrupt: &quench_runtime::ExecutionInterrupt,
) -> Option<(usize, usize)> {
    guard_trampoline()?;
    interrupt.poll_page()
}

/// The stack limit a native entry starting at the current stack pointer runs under.
pub(super) fn native_stack_limit() -> usize {
    let marker = 0u8;
    let stack_pointer = std::hint::black_box(&marker as *const u8 as usize);
    stack_pointer.saturating_sub(COMPILED_STACK_BUDGET)
}

/// A fault inside the running compiled call's guard reservation resumes at
/// the trampoline's landing with the trampoline's saved stack; anything else
/// belongs to the previous handler.
#[cfg(all(target_arch = "x86_64", target_os = "linux"))]
pub(super) extern "C" fn guard_fault(
    signal: i32,
    info: *mut libc::siginfo_t,
    context: *mut libc::c_void,
) {
    // SAFETY: supplied by the signal ABI.
    if unsafe { resume_guard_fault(info, context) } {
        return;
    }
    let Some(previous) = PREVIOUS_SEGV.get() else {
        std::process::abort();
    };
    unsafe {
        forward_guard_fault(signal, info, context, previous);
    }
}

#[cfg(all(target_arch = "x86_64", target_os = "linux"))]
pub(super) unsafe fn resume_guard_fault(
    info: *mut libc::siginfo_t,
    context: *mut libc::c_void,
) -> bool {
    let active = ACTIVE_CONTEXT.with(std::cell::Cell::get);
    // SAFETY: the kernel passes valid signal information and context.
    unsafe {
        let address = (*info).si_addr() as usize;
        if !active.is_null()
            && let Some(support) = guard_support()
        {
            let landing = if (*active).head.guard_start <= address
                && address < (*active).head.guard_end
            {
                Some(support.landing)
            } else if (*active).head.poll_start <= address && address < (*active).head.poll_end {
                Some(support.termination)
            } else {
                None
            };
            if let Some(landing) = landing {
                let context = &mut *context.cast::<libc::ucontext_t>();
                context.uc_mcontext.gregs[libc::REG_RSP as usize] =
                    (*active).head.entry_stack as i64;
                context.uc_mcontext.gregs[libc::REG_RIP as usize] = landing as i64;
                return true;
            }
        }
    }
    false
}
