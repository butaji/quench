//! The module's construction: its intrinsics, then its classes, then its export object. Each
//! part reads the ones before it, so they are built in this order.

use crate::host::shared_vm::operation;
use quench_runtime::{RootId, RootedError};

use crate::modules::js::{get, node_state, Context, Outcome};

use super::symbols::retain_slots;
use super::ticks::retain_ticks;
use super::{duplex, exports, legacy, readable, state, writable, Class, Intrinsics};

/// Builds the `stream` module and returns its export object.
pub(super) fn build(c: &mut Context<'_>) -> Outcome {
    let global = c.global_root()?;
    let mut intrinsics = build_intrinsics(c, global)?;
    node_state(c).borrow_mut().intrinsics.stream = Some(intrinsics);
    let classes = build_classes(c, global)?;
    retain_classes(c, &mut intrinsics, classes)?;
    node_state(c).borrow_mut().intrinsics.stream = Some(intrinsics);
    let stream = intrinsics.class(Class::Stream);
    exports::exports(
        c,
        stream,
        intrinsics.class(Class::Readable),
        intrinsics.class(Class::Writable),
        intrinsics.class(Class::Duplex),
        intrinsics.class(Class::Transform),
        intrinsics.class(Class::PassThrough),
    )?;
    intrinsics.module = c.retain(stream)?;
    node_state(c).borrow_mut().intrinsics.stream = Some(intrinsics);
    Ok(stream)
}

/// Builds each class, in dependency order: the emitter, the streams, their states, and the
/// buffer and duplex side they use.
fn build_classes(
    c: &mut Context<'_>,
    global: RootId,
) -> Result<[(Class, RootId); Class::COUNT], RootedError> {
    let emitter = get(c, global, "__nodeEventEmitter")?;
    let buffer = crate::modules::buffer_shared_vm::fast_buffer_constructor(c)?;
    let stream = legacy::build(c, emitter)?;
    let readable_state = state::build_readable_state(c)?;
    let writable_state = state::build_writable_state(c)?;
    let readable = readable::build(c, stream, readable_state)?;
    let writable = writable::build(c, stream, writable_state)?;
    let duplex = duplex::build_duplex(c, readable, writable)?;
    crate::modules::webstreams_shared_vm::adapters::install(c, readable, writable, duplex)?;
    let transform = duplex::build_transform(c, duplex)?;
    let pass_through = duplex::build_pass_through(c, transform)?;
    let duplex_side = duplex::build_duplex_side(c, duplex)?;
    Ok([
        (Class::Emitter, emitter),
        (Class::Stream, stream),
        (Class::Readable, readable),
        (Class::Writable, writable),
        (Class::Duplex, duplex),
        (Class::Transform, transform),
        (Class::PassThrough, pass_through),
        (Class::ReadableState, readable_state),
        (Class::WritableState, writable_state),
        (Class::Buffer, buffer),
        (Class::DuplexSide, duplex_side),
    ])
}

/// The fixed roots: the slot symbols, the scheduled operations, `nop`, and `Promise` as the
/// module found it.
fn build_intrinsics(c: &mut Context<'_>, global: RootId) -> Result<Intrinsics, RootedError> {
    let slots = retain_slots(c)?;
    let ticks = retain_ticks(c)?;
    let nop = c.host_function_named(operation!("streamNop"), "nop")?;
    let nop = c.retain(nop)?;
    let promise = get(c, global, "Promise")?;
    let promise_prototype = get(c, promise, "prototype")?;
    let promise_then = get(c, promise_prototype, "then")?;
    let promise_then = c.retain(promise_then)?;
    let promise = c.retain(promise)?;
    let undefined = c.undefined();
    Ok(Intrinsics {
        slots,
        classes: [undefined; Class::COUNT],
        ticks,
        nop,
        promise,
        promise_then,
        module: undefined,
    })
}

/// Retains each class's constructor in `Class` order.
fn retain_classes(
    c: &mut Context<'_>,
    intrinsics: &mut Intrinsics,
    classes: [(Class, RootId); Class::COUNT],
) -> Result<(), RootedError> {
    for (class, value) in classes {
        intrinsics.classes[class as usize] = c.retain(value)?;
    }
    Ok(())
}
