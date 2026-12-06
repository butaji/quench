//! dispatch_fast: field bases.
#![allow(unused_imports)]
use super::*;

/// The object a non-nested field record's base names: a register, or `this` where the lane
/// knows it. `None` for a nested site, whose record names no single base.
///
/// # Safety
/// As for `field_value_in_lane`.
#[inline(always)]
pub(super) unsafe fn single_field_base_in_lane(
    cx: *mut LaneContext,
    r: Registers,
    base: u16,
) -> Option<Value> {
    if quench_runtime::bytecode::FieldBase(base)
        .local_index()
        .is_some()
    {
        return None;
    }
    if base == quench_runtime::bytecode::FieldBase::NESTED {
        return None;
    }
    match quench_runtime::bytecode::FieldBase(base).register_index() {
        Some(register) => Some(r.get(register)),
        None => unsafe { fixed_this_in_lane(cx, r) },
    }
}

/// `this` where the lane holds it or the frame fixed it; `None` for a lexical `this`, which
/// the general lookup (`this_in_lane`) resolves with a call. Without that call, a handler's
/// fast path keeps its values in registers no callee preserves.
///
/// # Safety
/// `cx` is the running lane's context.
#[inline(always)]
pub(super) unsafe fn fixed_this_in_lane(cx: *mut LaneContext, r: Registers) -> Option<Value> {
    let this = r.this();
    if !this.is_deleted() {
        return Some(this);
    }
    let frame = (unsafe { vm(cx) })
        .call_stack
        .frames
        .get(unsafe { (*cx).frame() })?;
    frame.fixed_this.then_some(frame.this)
}

/// `this` as the context holds it, for a record whose cached hit answers only an object:
/// `DELETED` where the frame's binding decides it (`LaneContext::this`), which no cache entry
/// answers, so the record declines to its general form, which resolves the binding
/// (`fixed_this_in_lane`, `this_in_lane`). One load, with no test of its own.
///
/// # Safety
/// `cx` is the running lane's context.
#[inline(always)]
pub(super) unsafe fn held_this_in_lane(_cx: *mut LaneContext, r: Registers) -> Value {
    r.this()
}

/// The base of a single-base record whose handler was chosen for it (`single_base_handler`):
/// `this` when `THIS`, else the register the field names.
///
/// # Safety
/// As for `single_field_base_in_lane`; the record's base is `this` exactly when `THIS`.
#[inline(always)]
pub(super) unsafe fn known_field_base_in_lane<const THIS: bool>(
    cx: *mut LaneContext,
    r: Registers,
    base: u16,
) -> Option<Value> {
    if THIS {
        debug_assert_eq!(base, quench_runtime::bytecode::FieldBase::THIS.0);
        // Every caller reads a cached object field of it, which declines `DELETED`.
        Some(unsafe { held_this_in_lane(cx, r) })
    } else {
        debug_assert!(base < quench_runtime::bytecode::FieldBase::NESTED);
        Some(r.get(base))
    }
}

/// The instantiation of a single-base read handler that a record of base `base` takes: the
/// one for `this` or the one for a register. A nested record, which names no single base,
/// takes `nested`.
pub(super) fn single_base_handler(
    base: u16,
    this: Handler,
    register: Handler,
    nested: Handler,
) -> Handler {
    match base {
        base if base == quench_runtime::bytecode::FieldBase::THIS.0 => this,
        base if quench_runtime::bytecode::FieldBase(base)
            .register_index()
            .is_some() =>
        {
            register
        }
        // A nested record names no single base, and a local base (`FieldBase::local`) is no
        // register the single-base handlers could read.
        _ => nested,
    }
}

/// Whether a field record's base is one the single-base handlers read
/// (`known_field_base_in_lane`): `this` or a register, not a nested chain or a local slot.
pub(super) fn is_single_field_base(base: u16) -> bool {
    base == quench_runtime::bytecode::FieldBase::THIS.0
        || quench_runtime::bytecode::FieldBase(base)
            .register_index()
            .is_some()
}
