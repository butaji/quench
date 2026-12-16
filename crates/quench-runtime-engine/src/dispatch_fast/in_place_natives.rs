//! Every tier's one table of native calls that complete in place: no guest code, no raised
//! error. The lane and the interpreter both read it (`Vm::in_place_native_value`); a case
//! may allocate, and each caller notes that its own way.
use super::*;

mod collections;
use collections::*;
mod families;
use families::*;
pub(crate) use families::{in_place_in_loop, runs_no_guest_code};
mod objects;
use objects::*;
mod primitives;
use primitives::*;

#[quench_macros::ext(DispatchFastInPlaceNativesVm)]
impl Vm {
    /// A native call's value where its common case completes in place: the steady cases
    /// first (`Vm::steady_native_value`), then Math, the pure string methods, objects, collections
    /// and arrays, and primitives. `None` leaves the call to the native itself.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn in_place_native_value(
        &mut self,
        code: &ResidualProgram,
        native: Native,
        callee: Value,
        receiver: Value,
        args: &[Value],
    ) -> Option<Value> {
        self.in_place_native_value_inline(code, native, callee, receiver, args)
    }

    /// `in_place_native_value` inlined into its caller: the lane's native call
    /// (`string_or_native_call_in_lane`) enters the family function from its own frame.
    // Optimized handlers fold the native's families. Debug handlers share this body.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn in_place_native_value_inline(
        &mut self,
        code: &ResidualProgram,
        native: Native,
        callee: Value,
        receiver: Value,
        args: &[Value],
    ) -> Option<Value> {
        // One table read selects the families that can answer `native` (`IN_PLACE_FAMILIES`),
        // tried in the same order the cascade of all eight tried them.
        // The in-place bodies build in the running realm: another realm's native takes its
        // general call, which enters that realm (`Vm::native_realm`).
        if IN_PLACE_FAMILIES[native as usize] == 0 || self.native_realm(callee) != self.realm.globals {
            return None;
        }
        self.in_place_native_value_in_realm(code, native, callee, receiver, args)
    }

    /// `in_place_native_value_inline` of a callee proven a native of the running realm: a lean
    /// row's admitted identity (`prove_native_identity`), which a realm switch retires.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn in_place_native_value_in_realm(
        &mut self,
        code: &ResidualProgram,
        native: Native,
        callee: Value,
        receiver: Value,
        args: &[Value],
    ) -> Option<Value> {
        let families = IN_PLACE_FAMILIES[native as usize];
        if families == 0 {
            return None;
        }
        // The steady cases are the common ones: tried here, in the caller, so they do not carry
        // the frame of the whole cascade (`in_place_family_value`).
        if families & STEADY != 0
            && let Some(value) = self.steady_native_value(native, receiver, args)
        {
            return Some(value);
        }
        if (families & !STEADY) == 0 {
            return None;
        }
        // A pure String method alone: its body is the whole answer, so it skips the cascade.
        if families == PURE_STRING {
            return pure_string_value(self, code, native, receiver, args);
        }
        in_place_family_value(self, code, native, callee, receiver, args, families)
    }

    /// `value`, the in-place body's answer for `native`. Where that body declined (`None`), the
    /// call goes on to `native`'s general call with `declined_fast` naming it, so the general
    /// native skips the same body a second time.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn fast_declined(&mut self, native: Native, value: Option<Value>) -> Option<Value> {
        if value.is_none() {
            self.call.declined_fast = Some(native);
        }
        value
    }

    /// `fast_declined` for `indexOf` and `includes`, whose dense walk (`dense_search_resume`)
    /// can stop at a hole with the general steps still to run: the walk's index is recorded
    /// with `declined_fast`, so the general native resumes there.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn fast_search_declined(
        &mut self,
        native: Native,
        found: Result<Value, Option<usize>>,
    ) -> Option<Value> {
        match found {
            Ok(value) => Some(value),
            Err(resume) => {
                self.call.declined_fast = Some(native);
                self.call.declined_resume = resume;
                None
            }
        }
    }
}

/// The body of one family of `in_place_family_value`, answering `native` or declining with `None`.
type FamilyAnswer = fn(&mut Vm, &ResidualProgram, Native, Value, Value, &[Value]) -> Option<Value>;

/// The families other than `STEADY` and `ROW`, each with its body, in the order `in_place_family_value`
/// tries them. Each family's body takes the same arguments: a body that needs fewer ignores the rest.
const FAMILY_ANSWERS: &[(u16, FamilyAnswer)] = &[
    (MATH, |_, _, native, _, _, args| math_value(native, args)),
    (PURE_STRING, |vm, code, native, _, receiver, args| vm.pure_string_method_call(code, native, receiver, args)),
    (OBJECT, |vm, code, native, _, receiver, args| object_value(vm, code, native, receiver, args)),
    (COLLECTION, |vm, code, native, _, receiver, args| collection_value(vm, code, native, receiver, args)),
    (ARRAY, |vm, code, native, callee, receiver, args| array_value(vm, code, native, callee, receiver, args)),
    (INTERNAL_SLOT, |vm, _, native, callee, receiver, _| internal_slot_value(vm, native, callee, receiver)),
    (PRIMITIVE, |vm, _, native, _, receiver, args| primitive_value(vm, native, receiver, args)),
    (PRIMITIVE_LEAF, |vm, code, native, _, receiver, args| primitive_leaf_value(vm, code, native, receiver, args)),
];

/// `in_place_native_value` after its steady case: a native's in-place row (`in_place_row_value`),
/// else the families of `families` other than `STEADY`, in `FAMILY_ANSWERS` order, the first that
/// answers deciding. Out of line, so the steady case inlined into the caller does not carry this cascade's frame.
#[inline(never)]
fn in_place_family_value(
    vm: &mut Vm,
    code: &ResidualProgram,
    native: Native,
    callee: Value,
    receiver: Value,
    args: &[Value],
    families: u16,
) -> Option<Value> {
    // A native with an in-place row answers from its row's body alone (`in_place_row_value`).
    if families & ROW != 0 {
        return super::native_calls::in_place_row_value(vm, code, native, receiver, args);
    }
    for &(family, answer) in FAMILY_ANSWERS {
        if families & family != 0
            && let Some(value) = answer(vm, code, native, callee, receiver, args)
        {
            return Some(value);
        }
    }
    None
}

/// The in-place body of a pure String method (`Vm::pure_string_method_call`), out of line: the
/// only family of `native`, so no other family's arm is tried after it.
#[inline(never)]
fn pure_string_value(
    vm: &mut Vm,
    code: &ResidualProgram,
    native: Native,
    receiver: Value,
    args: &[Value],
) -> Option<Value> {
    vm.pure_string_method_call(code, native, receiver, args)
}

/// A `PRIMITIVE_LEAF` native's call made straight into its body, without the
/// general path's native activation and roots: none is observable, since the body runs no guest
/// code and no collection. A call that fails had no effect, so the general path repeats it to
/// raise its error under its activation.
fn primitive_leaf_value(
    vm: &mut Vm,
    code: &ResidualProgram,
    native: Native,
    receiver: Value,
    args: &[Value],
) -> Option<Value> {
    // Immediates, strings and BigInts: values whose conversions run no guest code.
    let primitive = |value: Value| {
        !value.is_heap()
            || vm.heap_reads().is_string(value)
            || matches!(vm.heap_reads().get(value), Some(Cell::BigInt(_)))
    };
    if !primitive(receiver)
        || !args.iter().all(|argument| primitive(*argument))
        || (string_leaf(native) && !vm.heap_reads().is_string(receiver))
    {
        return None;
    }
    let result = vm.call_primitive_native(code, native, receiver, args).ok();
    // A string method reads its receiver as text, which it may make on demand.
    vm.charge_materialized_text();
    result
}

/// A Math function of Numbers, which runs no guest code and observes no frame
/// (`number::math_inline_call`, and `math_numbers` of up to `MATH_INLINE_ARGUMENTS`).
fn math_value(native: Native, args: &[Value]) -> Option<Value> {
    if !native.is_math_function() {
        return None;
    }
    quench_runtime::vm::number::math_inline_call(native, args).or_else(|| {
        // Longer calls leave to the native, which converts them.
        let mut numbers = [0.0; quench_runtime::vm::number::MATH_INLINE_ARGUMENTS];
        let used = numbers.get_mut(..args.len())?;
        for (number, value) in used.iter_mut().zip(args) {
            *number = value.as_number()?;
        }
        quench_runtime::vm::number::math_numbers(native, used).map(Value::number)
    })
}

/// Natives that read the receiver's own record or the realm's state: a string's or function's text
/// (`String.prototype.toString`, `Function.prototype.toString`), a Map's iterators
/// (`Vm::collection_iterator` of a Map, which allocates the iterator), an iterator's close where
/// it has no `return` (`Vm::iterator_close_in_place`), and a legacy `RegExp` static getter
/// (`Vm::regexp_legacy_getter_in_place`). Any other receiver leaves the native to throw.
fn internal_slot_value(
    vm: &mut Vm,
    native: Native,
    callee: Value,
    receiver: Value,
) -> Option<Value> {
    use quench_runtime::tier_surface::IteratorKind;
    let kind = match native {
        Native::MapKeys => IteratorKind::MapKeys,
        Native::MapValues => IteratorKind::MapValues,
        Native::MapEntries => IteratorKind::MapEntries,
        Native::IteratorClose => return vm.iterator_close_in_place(receiver),
        Native::StringToString | Native::StringValueOf => {
            return vm.heap_reads().is_string(receiver).then_some(receiver);
        }
        Native::FunctionToString => {
            return vm
                .is_function(receiver)
                .then(|| vm.function_source_value(receiver))
                .flatten();
        }
        Native::RegExpLegacyGetter => return vm.regexp_legacy_getter_in_place(callee, receiver),
        _ => return None,
    };
    vm.heap_reads()
        .is_map(receiver)
        .then(|| vm.collection_iterator(receiver, kind).ok())
        .flatten()
}

/// A dense array's `splice`, `unshift`, `shift` and an array iterator's step over a plain array.
/// The rows of `native_calls` answer the others (`in_place_row_value`), and `array_building_value`
/// the array-building and reversing methods.
fn array_value(
    vm: &mut Vm,
    code: &ResidualProgram,
    native: Native,
    callee: Value,
    receiver: Value,
    args: &[Value],
) -> Option<Value> {
    match native {
        Native::ArraySplice => vm.plain_array_splice(code, callee, receiver, args),
        Native::ArrayUnshift => vm.plain_array_unshift(receiver, args),
        Native::ArrayShift => vm.plain_array_shift(receiver),
        Native::ArrayIteratorNext => vm.plain_array_iterator_next(callee, receiver),
        _ => array_building_value(vm, native, receiver, args),
    }
}

/// The array-building and reversing methods over a plain array, which `array_value` tries after
/// its mutators: `Array.from`, `Array.of`, `lastIndexOf`, `reverse`, `toReversed` and `with`.
fn array_building_value(
    vm: &mut Vm,
    native: Native,
    receiver: Value,
    args: &[Value],
) -> Option<Value> {
    match native {
        Native::ArrayFrom => vm.plain_array_from(receiver, args),
        Native::ArrayOf => vm.plain_array_of(receiver, args),
        Native::ArrayLastIndexOf => vm
            .prove_dense(receiver)
            .and_then(|proof| vm.plain_array_last_index_of(proof, args)),
        Native::ArrayReverse => vm.plain_array_reverse(receiver, args),
        Native::ArrayToReversed => vm
            .prove_dense(receiver)
            .and_then(|proof| vm.plain_array_to_reversed(proof, args)),
        Native::ArrayWith => {
            let with = vm
                .prove_dense(receiver)
                .and_then(|proof| vm.plain_array_with(proof, args));
            vm.fast_declined(native, with)
        }
        _ => None,
    }
}
