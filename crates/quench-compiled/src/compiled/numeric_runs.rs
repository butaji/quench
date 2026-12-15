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
