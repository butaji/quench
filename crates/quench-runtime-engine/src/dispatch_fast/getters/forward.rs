//! Getter forwards: the answer a trivial getter gives for a receiver without its call, proved at
//! the site's accessor entry (`memoize_getter`, `getter_forward`).
use super::*;
use quench_runtime::vm::AccessorForward;

/// `LaneGetterAnswer::memoize` at the site operand `site`, out of line.
#[inline(never)]
pub(super) fn memoize_getter(vm: &mut Vm, site: u16, getter: Value, base: Value) {
    let site = vm.field_cache_index(site);
    // SAFETY: as `Vm::script_call_entry`; nothing below resolves a target or collects. The
    // entry is a cached target of the running program.
    if let Some(entry) = vm.script_call_entry(getter).map(|entry| unsafe { *entry })
        && let Some(answer) = unsafe { getter_forward(vm, &entry, base) }
    {
        vm.memoize_getter_answer(base, site, getter, answer);
    }
}

/// What the getter `target` returns for `object` and every receiver of its layout, as a
/// forward (getters-as-calls.md, trivial accessors), recognized from its body:
/// - `return k` of a primitive constant that is no heap value (`constant_body_value`);
/// - `return this` (`CallEntry::ReadsThis`) of a getter that binds `object` itself;
/// - `return this.f` (`CallEntry::Reads`) whose returning `GetField` of `this` hits an own or
///   holder entry: that entry, which proves the receiver's shape itself;
/// - `return this.#f`: the private field's own slot its site recorded for `object`'s exact
///   shape under the getter's home (`Vm::site_private_field_entry`): the getter's identity
///   fixes its environment and so its home, and the shape fixes where the field is.
///
/// None of these can throw or run guest code for a receiver the forward admits: the data
/// field reads have no getter to call, so the call's absence is not observable.
///
/// # Safety
/// `target` is a cached target of the running program.
unsafe fn getter_forward(
    vm: &mut Vm,
    target: &ScriptCallTarget,
    object: Value,
) -> Option<AccessorForward> {
    if let Some(value) = unsafe { constant_body_value(target) } {
        return (!value.is_heap()).then_some(AccessorForward::Constant(value));
    }
    if direct_call_this_in_lane(vm, target, object) != Some(object) {
        return None;
    }
    match target.entry {
        CallEntry::ReadsThis => Some(AccessorForward::Receiver),
        // SAFETY: a `Reads` target of the running program holds its returning record first.
        CallEntry::Reads => unsafe { returning_read_forward(vm, target, object) },
        _ => None,
    }
}

/// The forward of a `Reads` getter's returning record: `return this.f` of an own or holder entry,
/// or `return this.#f` of the private slot its site recorded for `object`'s exact shape.
///
/// # Safety
/// `target` is a `Reads` target of the running program, holding its returning record first.
unsafe fn returning_read_forward(
    vm: &mut Vm,
    target: &ScriptCallTarget,
    object: Value,
) -> Option<AccessorForward> {
    match unsafe { LeafRead::of(target) }? {
        LeafRead::Field {
            base,
            kind: RETURNING_FIELD_OWN | RETURNING_FIELD_HOLDER,
            cache_site,
        } if base == quench_runtime::bytecode::FieldBase::THIS => {
            Some(AccessorForward::Field(vm.field_cache_entry(cache_site)))
        }
        LeafRead::Private {
            base,
            site,
            environment,
            ..
        } if base == quench_runtime::bytecode::FieldBase::THIS => {
            let answer = vm.site_private_field_entry(site, environment)?;
            let receiver = vm.heap_reads().object_record(object)?;
            (quench_edge::ShapeId::from_raw(answer.receiver) == receiver.exact_shape())
                .then_some(AccessorForward::Field(answer))
        }
        _ => None,
    }
}
