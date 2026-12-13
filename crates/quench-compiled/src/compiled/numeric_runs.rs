//! The interrupt pointer a compiled body polls, the run of a numeric body entry, and the context a
//! guard fault resumes from.

use super::*;

/// Bind the activation's stable interrupt capability. The pointer is invariant;
/// the byte it addresses remains atomic and must be read at every safepoint.
pub(super) fn native_interrupt_pointer(
    builder: &mut FunctionBuilder<'_>,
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
        &mut stage,
        quench_runtime::staged::machine::Lane::I64,
        invariant(),
        context,
        offset,
    )
}

/// Runs numeric body `entry` on `arguments`, the window whose first slots are the call's
/// Values, under `interrupt`; the body proves each a Number once.
pub(super) fn run_numeric_entry(
    entry: BodyEntry,
    arguments: *const u64,
    interrupt: &quench_runtime::ExecutionInterrupt,
    poll_page: Option<(usize, usize)>,
) -> BodyReturn {
    let flag = poll_page.map_or_else(
        || std::ptr::from_ref(interrupt.attention_flag()),
        |(start, _)| start as *const std::sync::atomic::AtomicBool,
    );
    let mut context = CallContext::native_adapter(std::ptr::null_mut(), flag, poll_page);
    context.interrupt_owner = interrupt;
    let descriptor = entry_protocol::EntryDescriptor {
        kind: entry_protocol::EntryKind::Numeric,
        receiver: 0,
        captures: 0,
        registers: arguments,
        entry,
    };
    // SAFETY: the region reads only its parameter slots, which `arguments` holds for the
    // call, and its ABI does not inspect the adapter payload.
    let returned = unsafe { entry_protocol::enter(&mut context, &descriptor) };
    entry_protocol::numeric_result(&descriptor, returned)
}

thread_local! {
    /// The context of the compiled call running on this thread, which a
    /// guard fault resumes from.
    pub(super) static ACTIVE_CONTEXT: std::cell::Cell<*mut CallContext> =
        const { std::cell::Cell::new(std::ptr::null_mut()) };
}
