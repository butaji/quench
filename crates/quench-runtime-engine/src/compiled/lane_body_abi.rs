//! The lane body ABI: a body returns its status and result word in two registers.

use super::*;
#[allow(unused_imports)]
use crate::ext_traits::*;

pub(crate) use quench_runtime::vm::engine_types::BodyReturn;

pub(crate) use quench_runtime::vm::engine_types::BodyEntry;

/// Runs lane body `entry` through the fault-resuming trampoline: the shared trampoline
/// passes registers through, so a body's second result register reaches its caller.
///
/// # Safety
/// As `enter_wasm`, for a body of the lane body ABI.
pub(crate) unsafe fn enter_body(
    context: &mut CallContext,
    this: u64,
    captures: u64,
    registers: *const u64,
    entry: BodyEntry,
) -> BodyReturn {
    /// The trampoline typed for a body: its fifth argument is unused.
    type BodyTrampoline = unsafe extern "C" fn(
        *mut CallContext,
        u64,
        u64,
        *const u64,
        *mut u64,
        BodyEntry,
    ) -> BodyReturn;
    let pointer: *mut CallContext = context;
    // SAFETY: as the caller promises; one machine-code trampoline, and both ABIs return in the
    // same registers.
    unsafe {
        enter_compiled(pointer, |trampoline| match trampoline {
            Some(trampoline) => std::mem::transmute::<Trampoline, BodyTrampoline>(trampoline)(
                pointer,
                this,
                captures,
                registers,
                std::ptr::null_mut(),
                entry,
            ),
            None => entry(pointer, this, captures, registers),
        })
    }
}
