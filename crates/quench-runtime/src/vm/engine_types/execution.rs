//! Execution modes and native fault handling.

use super::*;

/// Compose a host's POSIX signal delivery with owned native-fault recovery.
/// Prepare before installing the host observer, then let recovery consume its
/// owned faults before enqueuing ordinary host signal notifications.
pub struct NativeFaultHandler;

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
    // Expose the build capability to callers in host crates, so unavailable
    // fallback branches cannot retain an interpreter or source compiler.
    #[inline(always)]
    pub fn allows_dynamic_execution(self) -> bool {
        crate::DYNAMIC_EXECUTION_ENABLED
            && match self {
                Self::Interpreted | Self::Compiled => true,
                #[cfg(feature = "native-execution")]
                Self::NativeOnly => false,
            }
    }
}
