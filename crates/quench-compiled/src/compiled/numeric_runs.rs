//! The interrupt pointer a compiled body polls, the run of a numeric body entry, and the context a
//! guard fault resumes from.

use super::*;

/// Bind the activation's stable interrupt capability. The pointer is invariant;
/// the byte it addresses remains atomic and must be read at every safepoint.
pub(super) fn native_interrupt_pointer(
    builder: &mut Builder<'_>,
    context: ir::Value,
    fault_poll: bool,
) -> ir::Value {
    let offset = if fault_poll {
        std::mem::offset_of!(CallContext, head.poll_start) as i32
    } else {
        CONTEXT_INTERRUPT
    };
    let mut stage = object_slots::emit(builder);
    quench_runtime::staged::emitted_words::load(
        stage.machine(),
        quench_runtime::staged::machine::Lane::I64,
        invariant(),
        context,
        offset,
    )
}

thread_local! {
    /// The context of the compiled call running on this thread, which a
    /// guard fault resumes from.
    pub(super) static ACTIVE_CONTEXT: std::cell::Cell<*mut CallContext> =
        const { std::cell::Cell::new(std::ptr::null_mut()) };
}

/// Runs `body` with no active context while it runs, catching a panic, then restores the active context. The VM's own
/// code and any host or guest helper run outside compiled code, so a fault there is never mistaken for a generated-code fault.
pub(super) fn outside_native<T>(body: impl FnOnce() -> T) -> std::thread::Result<T> {
    let active = ACTIVE_CONTEXT.with(|current| current.replace(std::ptr::null_mut()));
    let called = std::panic::catch_unwind(std::panic::AssertUnwindSafe(body));
    ACTIVE_CONTEXT.with(|current| current.set(active));
    called
}
