//! Execution modes and native fault handling.

use super::*;

/// Compose a host's POSIX signal delivery with owned native-fault recovery.
/// Prepare before installing the host observer, then let recovery consume its
/// owned faults before enqueuing ordinary host signal notifications.
pub struct NativeFaultHandler;

impl NativeFaultHandler {
    /// Ensure owned native-fault recovery is prepared before a host installs a signal observer.
    pub fn prepare(signal: i32) {
        crate::vm::engine_calls::fault_handler_prepare(signal);
    }

    /// Consume an owned native guard/poll fault inside a POSIX `SA_SIGINFO` signal handler.
    ///
    /// # Safety
    /// Arguments must be the original kernel-supplied `SA_SIGINFO` handler arguments on the
    /// interrupted thread.
    pub unsafe fn resume(
        signal: i32,
        info: *mut libc::siginfo_t,
        context: *mut libc::c_void,
    ) -> bool {
        // SAFETY: forwarded from the signal-handler contract.
        unsafe { crate::vm::engine_calls::fault_handler_resume(signal, info, context) }
    }
}

/// How the shared VM executes guest functions. The dynamic modes share the
/// interpreter/JIT; NativeOnly requires linked code. All use the same heap,
/// frames and host APIs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ExecutionMode {
    /// The shared interpreter: general loop and fast lane.
    #[default]
    Interpreted,
    /// Hot supported JavaScript functions and Wasm functions run as native code.
    Compiled,
    /// Require linked guest code at every entry; reject interpreter/JIT fallback.
    /// This execution check does not itself remove compiler code from the binary.
    #[cfg(feature = "native-execution")]
    NativeOnly,
}

impl ExecutionMode {
    // Read only through `ExecutionState::interprets`, so unavailable fallback branches
    // cannot retain an interpreter or source compiler.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn allows_dynamic_execution(self) -> bool {
        crate::DYNAMIC_EXECUTION_ENABLED
            && match self {
                Self::Interpreted | Self::Compiled => true,
                #[cfg(feature = "native-execution")]
                Self::NativeOnly => false,
            }
    }
}
