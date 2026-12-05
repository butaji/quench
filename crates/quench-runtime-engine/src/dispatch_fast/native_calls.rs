//! Calls the lane answers in place for their common case (else `native_call_miss`), and
//! for-in's step (`fast_names_step`, the loop exit's row).
use super::*;
#[allow(unused_imports)]
use crate::ext_traits::*;
use quench_runtime::staged::Concrete;
use quench_runtime::staged::call_complete::{
    concrete_returns_callee_completion, concrete_write_call_result,
};
use quench_runtime::vm::object_get::ordinary_chain::ChainRead;
mod in_place_handlers;
mod math_calls;
use in_place_handlers::IN_PLACE_HANDLERS;
use math_calls::{MATH_ROWS, math_handler};
pub(crate) use math_calls::{
    install_math_field_call, math_field_call_handlers, math_miss_of, math_row_resume,
};

/// The natives whose steady case (`Vm::steady_native_value`) a `Call` site makes under its own
/// handler, one instantiation of `builtin_miss` per row: the native is a constant of the
/// handler, so its entry is a direct call and the site tests only the callee's identity.
macro_rules! builtin_rows {
    ($($row:literal => $native:ident),* $(,)?) => {
        const fn row_native(row: u8) -> Native {
            match row { $($row => Native::$native,)* _ => unreachable!() }
        }
        fn builtin_row(native: Native) -> Option<u8> {
            match native { $(Native::$native => Some($row),)* _ => None }
        }
        /// The protocol row of a Call of builtin row `row` (`native_call_handler`).
        const fn builtin_handler(row: u8) -> Handler {
            match row { $($row => protocol_handler::<{ quench_runtime::staged::forms::PLAIN_CALL_ROW }, ACC_NONE, { protocol_family::LEAF_CALL | (BUILTIN_KIND | $row) as u16 }>(),)* _ => call_row::<{ protocol_family::NATIVE_CALL | protocol_misses::native_call::NATIVE as u16 }>() }
        }
        /// The miss body of builtin row `row` (`leaf_call_miss_of`).
        pub(crate) const fn builtin_miss_of(row: u8) -> Handler {
            match row { $($row => builtin_miss::<$row> as Handler,)* _ => native_call_miss }
        }
        /// The builtin rows, whose identity slots come first (`NativeIdentities`).
        const BUILTIN_ROWS: usize = [$($row),*].len();
    };
}
builtin_rows!(
    0 => MapGet, 1 => MapHas, 2 => MapSet, 3 => SetHas, 4 => WeakMapGet, 5 => WeakMapHas,
    6 => WeakSetHas, 7 => StringCharAt, 8 => ArrayIsArray, 9 => StringCharCodeAt, 10 => ArrayPush, 11 => ArrayPop,
    12 => JsonStringify, 13 => DateNow, 14 => RegExpTest, 15 => RegExpExec,
);

use quench_runtime::vm::engine_types::MAX_IN_PLACE_ROWS;

/// No row (`IN_PLACE_ROW_OF`).
const NO_IN_PLACE_ROW: u16 = u16::MAX;

/// The rows' natives by discriminant, and how many there are.
const IN_PLACE_ROW_NATIVES: ([u16; MAX_IN_PLACE_ROWS], usize) = {
    let mut natives = [0; MAX_IN_PLACE_ROWS];
    let (mut index, mut rows) = (0, 0);
    while index < Native::COUNT {
        if super::in_place_natives::runs_no_guest_code(Native::from_discriminant(index).unwrap()) {
            natives[rows] = index;
            rows += 1;
        }
        index += 1;
    }
    (natives, rows)
};

/// The lean rows, whose identity slots follow the Math rows' (`NativeIdentities`).
const IN_PLACE_ROWS: usize = IN_PLACE_ROW_NATIVES.1;
const _: () = assert!(
    IN_PLACE_ROWS <= MAX_IN_PLACE_ROWS,
    "raise MAX_IN_PLACE_ROWS and the handler arms"
);

/// Each native's lean row, `NO_IN_PLACE_ROW` for one that runs guest code.
const IN_PLACE_ROW_OF: [u16; Native::COUNT as usize] = {
    let mut rows = [NO_IN_PLACE_ROW; Native::COUNT as usize];
    let mut row = 0;
    while row < IN_PLACE_ROWS {
        rows[IN_PLACE_ROW_NATIVES.0[row] as usize] = row as u16;
        row += 1;
    }
    rows
};

/// The native of lean row `row`. A row past the derived ones names a native with no in-place
/// family, whose handler is never installed and folds to its miss.
const fn in_place_row_native(row: u8) -> Native {
    if (row as usize) < IN_PLACE_ROWS {
        match Native::from_discriminant(IN_PLACE_ROW_NATIVES.0[row as usize]) {
            Some(native) => native,
            None => Native::MathInitialize,
        }
    } else {
        Native::MathInitialize
    }
}

/// The lean row handler of `native`, where it runs no guest code.
fn in_place_handler(native: Native) -> Option<Handler> {
    let row = IN_PLACE_ROW_OF[native as usize];
    if row == NO_IN_PLACE_ROW {
        return None;
    }
    Some(IN_PLACE_HANDLERS[row as usize])
}

use quench_runtime::vm::engine_types::IDENTITY_SLOTS;
const _: () = assert!(
    BUILTIN_ROWS + MATH_ROWS + IN_PLACE_ROWS == IDENTITY_SLOTS,
    "set engine_types::IDENTITY_SLOTS to the rows"
);

/// The identity slot of lean row `row`. A row past the derived ones (`in_place_row_native`),
/// never installed, reads the first slot, so its handler stays in bounds.
const fn in_place_slot(row: u8) -> usize {
    if (row as usize) < IN_PLACE_ROWS {
        BUILTIN_ROWS + MATH_ROWS + row as usize
    } else {
        0
    }
}

/// The identity slot of Math row `row`.
const fn math_slot(row: u8) -> usize {
    BUILTIN_ROWS + row as usize
}

/// Whether `callee` is `native`, the native of identity slot `slot`: the row's admission, one
/// compare of the callee word against the identity the lane proved
/// (`staged::guard::same_word`), else the proof from the callee's record, made once a
/// generation (`prove_native_identity`).
#[inline(always)]
fn native_admitted(vm: &mut Vm, callee: Value, slot: usize, native: Native) -> bool {
    quench_runtime::staged::call_native::concrete_admit_identity(
        callee.to_bits(),
        vm.lane_stack.native_identities.0[slot],
    ) || prove_native_identity(vm, callee, slot, native)
}

/// `native_admitted` past its compare: whether `callee`'s record is `native`'s, which the slot
/// then holds until the generation ends.
#[cold]
#[inline(never)]
fn prove_native_identity(vm: &mut Vm, callee: Value, slot: usize, native: Native) -> bool {
    let proved = callee_is_native(vm, callee, native);
    if proved {
        vm.lane_stack.native_identities.0[slot] = callee.to_bits();
    }
    proved
}

/// The natives whose in-place body is called directly (`in_place_row_value`), not through the
/// family table of `Vm::in_place_native_value` (`in_place_natives`' `ROW` family). Their lean
/// rows are the derived ones (`in_place_handler`), like every other in-place native's.
macro_rules! in_place_rows {
    ($($row:literal => $native:ident),* $(,)?) => {
        /// The in-place row of `native`, or `None` where no row serves it (`in_place_natives`).
        pub(crate) const fn in_place_row(native: Native) -> Option<u8> {
            match native { $(Native::$native => Some($row),)* _ => None }
        }
    };
}
in_place_rows!(
    0 => ArraySlice, 1 => ArrayConcat, 2 => ArrayIndexOf, 3 => ArrayIncludes, 4 => ArrayJoin,
    5 => ArrayAt, 6 => ArrayFill, 7 => ObjectKeys, 8 => ObjectAssign,
    9 => StringTrim, 10 => StringIndexOf, 11 => StringSlice, 12 => StringSplit,
    13 => StringToUpperCase, 14 => StringToLowerCase, 15 => StringPadStart,
    16 => StringStartsWith, 17 => StringIncludes,
);

script_handler! {
    /// A `Call` site whose callee was the native of builtin row `ROW` (`native_call_handler`): the
    /// native's admission (`native_admitted`, the staged `guard::same_word`), then that call in its
    /// steady case (`Vm::steady_native_value`). Any other callee or case takes
    /// `native_call_miss`.
    pub(crate) fn builtin_miss<ROW: u8>(cx, r, ip, i, view) {
        let vm = unsafe { vm(cx) };
        let native = const { row_native(ROW) };
        let value = if !native_admitted(vm, r.get(i.b), ROW as usize, native) {
            None
        } else if const { matches!(row_native(ROW), Native::RegExpTest | Native::RegExpExec) } {
            // A RegExp method's steady call (`Vm::steady_regexp_call`), entered from the site
            // without the general native protocol; an error it raises completes as
            // `native_call_miss`'s does.
            // SAFETY: the call's window is registers of the running function; the context's
            // program outlives the lane run.
            let (args, code) = unsafe { (call_window_in_lane(r, i), &*(*cx).code) };
            let result_used = ImmediateLayout::call_result_used_in_lane(i.imm());
            match args.first().and_then(|&subject| vm.steady_regexp_call(code, native, r.get(i.c), subject, result_used)) {
                Some(Ok(value)) => Some(value),
                Some(Err(error)) => {
                    note_allocation(vm);
                    vm.lane_completion.raise(error);
                    resume!(cx, native_complete_in_lane(cx, ip, i, None))
                }
                None => None,
            }
        } else {
            // SAFETY: the call's window is registers of the running function.
            vm.steady_native_value(native, r.get(i.c), unsafe { call_window_in_lane(r, i) })
        };
        let Some(value) = value else {
            sibling!(native_call_miss, r, ip, Carried::script(cx))
        };
        // A steady case may allocate; a due collection runs at the lane's next safepoint.
        note_allocation(vm);
        r.set(i.a, value);
        next!(cx, r, following(ip), Carried::script(cx))
    }
}

/// The in-place body of an `in_place_rows` native, called directly with its receiver and
/// arguments. Each arm is the body `Vm::in_place_native_value` reaches for that native, with
/// the same arguments and the same preconditions. `None` leaves the call to the native.
#[inline(always)]
pub(crate) fn in_place_row_value(
    vm: &mut Vm,
    code: &ResidualProgram,
    native: Native,
    receiver: Value,
    args: &[Value],
) -> Option<Value> {
    // A new attempt clears any flag a previous attempt left for its general native.
    vm.declined_fast = None;
    let first = args.first().copied().unwrap_or(Value::UNDEFINED);
    match native {
        Native::ArraySlice => {
            let sliced = vm.plain_array_slice(receiver, args);
            vm.fast_declined(native, sliced)
        }
        Native::ArrayConcat => {
            let joined = vm.array_concat_dense(receiver, args);
            vm.fast_declined(native, joined)
        }
        Native::ArrayIndexOf | Native::ArrayIncludes => {
            let found = vm.dense_search_resume(native, receiver, args);
            vm.fast_search_declined(native, found)
        }
        Native::ArrayJoin => vm.plain_array_join(receiver, args),
        Native::ArrayAt => vm.plain_array_at(receiver, args),
        Native::ArrayFill => vm.plain_array_fill(receiver, args),
        Native::ObjectKeys => {
            let listed = vm.plain_enumerable_own_properties(
                first,
                quench_runtime::vm::object_keys::EnumerableOwnPropertyKind::Key,
            );
            vm.fast_declined(native, listed)
        }
        Native::ObjectAssign => {
            let copied = vm.plain_object_assign(args);
            vm.fast_declined(native, copied)
        }
        // Each string row's body, folded to it by `pure_string_method_call`'s inlining.
        Native::StringSplit => {
            let parts = vm.pure_string_method_call(code, native, receiver, args);
            vm.fast_declined(native, parts)
        }
        Native::StringTrim
        | Native::StringIndexOf
        | Native::StringSlice
        | Native::StringToUpperCase
        | Native::StringToLowerCase
        | Native::StringPadStart
        | Native::StringStartsWith
        | Native::StringIncludes => vm.pure_string_method_call(code, native, receiver, args),
        _ => None,
    }
}

script_handler! {
    /// A `Call` site whose callee was the native of lean row `ROW` (`in_place_rows`): the
    /// native's admission (`native_admitted`, one compare of the callee word), then its in-place
    /// body over the call's window, read where it lies, and the value stored to the call's
    /// register: the steps `native_call_miss` reaches through `native_value_in_lane` for this
    /// native, in the same order, without its dispatch. Any other callee or case takes
    /// `native_call_miss`, which tries the same body again and then calls the native.
    fn lane_call_in_place<ROW: u8>(cx, r, ip, i, view) {
        // SAFETY: the context's program outlives the lane run.
        let mut body = InPlaceLane::<ROW> { cx, code: unsafe { &*(*cx).code }, callee: r.get(i.b), count: usize::from(ImmediateLayout::argument_count(i.imm())) };
        if in_place_call(cx, r, i, const { in_place_slot(ROW) }, const { in_place_row_native(ROW) }, &mut body).is_none() {
            sibling!(native_call_miss, r, ip, Carried::script(cx))
        }
        // An in-place body may allocate; a due collection runs at the lane's next safepoint.
        note_allocation(unsafe { vm(cx) });
        next!(cx, r, following(ip), Carried::script(cx))
    }
}

/// The in-place call `i` of `native`, identity slot `slot`, by the shared step the b-jit's builtin rows
/// run (`call_native::step_in_place_call_of`): the callee admitted against the identity the lane proved,
/// `body` over the window where it lies, the result stored. A callee the slot does not hold yet is proved
/// once (`prove_native_identity`) first. `None`, having written nothing, for any other.
#[inline(always)]
fn in_place_call<B: quench_runtime::staged::call_native::InPlaceBody<Concrete>>(
    cx: *mut LaneContext,
    r: Registers,
    i: &LaneInstruction,
    slot: usize,
    native: Native,
    body: &mut B,
) -> Option<u64> {
    let vm = unsafe { vm(cx) };
    let call = quench_runtime::staged::call_native::InPlaceCall {
        callee: i.b,
        receiver: i.c,
        arguments: ImmediateLayout::call_window_base(i.imm()),
        result: i.a,
    };
    // A callee the slot does not hold yet is proved first, out of line, as `native_admitted` does.
    let (callee, held) = (r.get(i.b), vm.lane_stack.native_identities.0[slot]);
    let identity = if callee.to_bits() == held {
        held
    } else if prove_native_identity(vm, callee, slot, native) {
        callee.to_bits()
    } else {
        return None;
    };
    quench_runtime::staged::call_native::step_in_place_call_of(
        &mut Concrete::new(std::ptr::null()),
        body,
        r.0.expose_provenance() as u64,
        identity,
        call,
        (),
    )
}

/// The window of `count` values at the address `arguments`.
///
/// # Safety
/// `arguments` is a window of registers of the running function, which no in-place body moves.
#[inline(always)]
unsafe fn window_at<'a>(arguments: u64, count: usize) -> &'a [Value] {
    unsafe {
        std::slice::from_raw_parts(
            std::ptr::with_exposed_provenance::<Value>(arguments as usize),
            count,
        )
    }
}

/// The interpreter's in-place body of `native` (`call_native::InPlaceBody`): `Vm::in_place_native_value`
/// of `callee` over the call's window of `count` values, a `DataView` float64 access first; the row's native a constant.
struct InPlaceLane<'a, const ROW: u8> {
    cx: *mut LaneContext,
    code: &'a ResidualProgram,
    callee: Value,
    count: usize,
}

impl<const ROW: u8> quench_runtime::staged::call_native::InPlaceBody<Concrete>
    for InPlaceLane<'_, ROW>
{
    #[inline(always)]
    fn in_place_value(
        &mut self,
        _stage: &mut Concrete,
        receiver: u64,
        arguments: u64,
        _miss: (),
    ) -> Option<u64> {
        // SAFETY: `in_place_call`'s window; the running lane's context.
        let (args, vm) = unsafe { (window_at(arguments, self.count), vm(self.cx)) };
        let (native, receiver) = (
            const { in_place_row_native(ROW) },
            Value::from_bits(receiver),
        );
        if let Some(value) = const {
            matches!(
                in_place_row_native(ROW),
                Native::DataViewGetFloat64 | Native::DataViewSetFloat64
            )
        }
        .then(|| vm.data_view_access_of(native, receiver, args))
        .flatten()
        {
            if vm.execution_mode == quench_runtime::vm::ExecutionMode::Compiled {
                vm.programs
                    .note_js_jit_dataview_float64(native == Native::DataViewSetFloat64);
            }
            return Some(value.to_bits());
        }
        vm.in_place_native_value_inline(self.code, native, self.callee, receiver, args)
            .map(Value::to_bits)
    }
}

/// The interpreter's in-place body of a Math function (`call_native::InPlaceBody`): its staged row of Number
/// arguments over the call's window of `count` values (`call_native::concrete_math_call`).
struct MathLane {
    call: quench_runtime::staged::call_native::MathCall,
    count: usize,
}

impl quench_runtime::staged::call_native::InPlaceBody<Concrete> for MathLane {
    #[inline(always)]
    fn in_place_value(
        &mut self,
        _stage: &mut Concrete,
        _receiver: u64,
        arguments: u64,
        _miss: (),
    ) -> Option<u64> {
        // SAFETY: `in_place_call`'s window.
        quench_runtime::staged::call_native::concrete_math_call(self.call, unsafe {
            window_at(arguments, self.count)
        })
        .map(Value::to_bits)
    }
}

/// The handler a `Call` site whose callee resolved to `native` takes from then on
/// (`script_call_resolve_miss`): a native whose common case the lane makes in place has its
/// own handler, which tests the callee's identity once and hands any other call to
/// `native_call_miss`, the handler of every other native. A call returning its result
/// completes its caller, which only `native_call_miss` makes. An array callback method's site
/// whose result nothing reads (`result_dead`, asked only there) takes the form that may
/// discard it (`call_array_callback_miss`'s `DISCARDS`). A `String.prototype.replace` whose
/// result only the `GetField "length"` after it reads (`length_only`, asked only there) takes
/// the replacement's length without building it (`regexp_calls::replace_length_handler`).
pub(crate) fn native_call_handler(
    native: Native,
    i: &LaneInstruction,
    result_dead: impl FnOnce() -> bool,
    length_only: impl FnOnce() -> bool,
) -> Handler {
    if concrete_returns_callee_completion(i.a) {
        return call_row::<
            { protocol_family::NATIVE_CALL | protocol_misses::native_call::NATIVE as u16 },
        >();
    }
    match native {
        native if let Some(row) = builtin_row(native) => builtin_handler(row),
        native if let Some(handler) = math_handler(native) => handler,
        Native::StringReplace if length_only() => super::regexp_calls::replace_length_handler(),
        native if let Some(handler) = in_place_handler(native) => handler,
        native if super::number::math_numbers_inline(native) => protocol_handler::<
            { quench_runtime::staged::forms::PLAIN_CALL_ROW },
            ACC_NONE,
            { protocol_family::ENTRY | protocol_misses::entry::CALL_MATH as u16 },
        >(),
        native if native.is_array_callback() && result_dead() => protocol_handler::<
            { quench_runtime::staged::forms::PLAIN_CALL_ROW },
            ACC_NONE,
            {
                protocol_family::ENTRY
                    | protocol_misses::entry::CALL_ARRAY_CALLBACK_DISCARDING as u16
            },
        >(),
        native if native.is_array_callback() => protocol_handler::<
            { quench_runtime::staged::forms::PLAIN_CALL_ROW },
            ACC_NONE,
            { protocol_family::ENTRY | protocol_misses::entry::CALL_ARRAY_CALLBACK as u16 },
        >(),
        _ => call_row::<
            { protocol_family::NATIVE_CALL | protocol_misses::native_call::NATIVE as u16 },
        >(),
    }
}

/// A lane body's call of a native: one that completes in place (`Vm::in_place_native_value`: no
/// guest code, no raised error, no frame observed) writes its value to the call's register, which
/// the body reads as it reads a completed script call's, so the body stays native across
/// `Math.imul`, a string method or a collection read. Any other native is called out
/// (`body_native_out_in_lane`). A call that returns its result is a miss, which leaves the body at the call.
/// And whether the native answered in place, which pushed no frame (`body_calls::body_call_status`).
pub(crate) fn body_native_call_in_lane(
    cx: *mut LaneContext,
    call: &super::body_forms::BodyCall,
    callee: Value,
    receiver: Value,
) -> (u64, bool) {
    use crate::compiled::LANE_CALL_COMPLETED;
    let vm = unsafe { vm(cx) };
    let Some(FunctionRecord {
        kind: FunctionKind::Native(native),
        ..
    }) = vm.function_record(callee)
    else {
        return (
            super::lane_body_stats::miss(vm, super::lane_body_stats::Miss::NativeNotNative),
            false,
        );
    };
    let native = *native;
    // SAFETY: the context's program outlives the lane run; the values are registers of the
    // running function, which the native reads before anything can move them. A RegExp method takes the interpreter's steady call (`steady_regexp_in_lane`).
    let (code, args) = unsafe { (&*(*cx).code, call.values()) };
    if quench_runtime::fallback::on() {
        crate::compiled::fallback_sites::opaque_native(cx, call, code, native);
    }
    let Some(value) = vm
        .in_place_native_value(code, native, callee, receiver, &args)
        .or_else(|| {
            super::regexp_calls::steady_regexp_in_lane(
                cx,
                unsafe { &*call.ip },
                native,
                receiver,
                &args,
            )
            .and_then(Result::ok)
        })
    else {
        // A returning call the native makes out of line is the lane's to complete.
        if call.site.returns {
            return (
                super::lane_body_stats::miss(vm, super::lane_body_stats::Miss::Returning),
                false,
            );
        }
        return (
            body_native_out_in_lane(cx, call, native, (callee, receiver), &args),
            false,
        );
    };
    // A returning call's value completes the body: it reads the call's register, as it does a
    // returning script call's (`Lowering::return_register`, `steps::completing`).
    note_allocation(vm);
    concrete_write_call_result(
        call.registers.0.expose_provenance() as u64,
        call.site.result,
        value,
    );
    (LANE_CALL_COMPLETED, true)
}

script_handler! {
    /// `native_call_miss` of `Reflect.get`, read once along an ordinary chain
    /// (`Vm::reflect_chain_read`): a data value or an absent key completes the call in place,
    /// an accessor with a getter is that getter's activation with the receiver argument as
    /// `this` (`activate_getter_in_lane`), whose completion is the call's value; any other
    /// call is the native's (`native_call_value_in_lane`).
    #[inline(never)]
    pub(crate) fn reflect_get_miss<>(cx, r, ip, i, view) {
        let vm = unsafe { vm(cx) };
        // SAFETY: the window is registers of the running function, read before anything runs.
        let window = unsafe { call_window_in_lane(r, i) };
        if concrete_returns_callee_completion(i.a) && !returning_call_admitted(cx) {
            return exit(ip);
        }
        let read = match window {
            [target, key, ..] => vm.reflect_chain_read(*target, *key).map(|read| (read, window.get(2).copied().unwrap_or(*target))),
            _ => None,
        };
        match read {
            Some((ChainRead::Value(value), _)) => resume!(cx, native_complete_in_lane(cx, ip, i, Some(value))),
            Some((ChainRead::Absent, _)) => resume!(cx, native_complete_in_lane(cx, ip, i, Some(Value::UNDEFINED))),
            Some((ChainRead::Getter(Some(getter)), receiver)) if !getter.is_undefined() => {
                match activate_getter_in_lane(cx, r, ip, getter, receiver, None) {
                    Ok((registers, base)) => next!(cx, registers, base, Carried::script(cx)),
                    Err(next) => next,
                }
            }
            _ => resume!(cx, native_call_value_in_lane(cx, r, ip, i, Native::ReflectGet)),
        }
    }
}

/// The handler of a `Reflect.get` call site (`native_call_miss`'s sibling).
pub(crate) fn reflect_get_call_handler() -> Handler {
    protocol_handler::<
        { quench_runtime::staged::forms::PLAIN_CALL_ROW },
        ACC_NONE,
        { protocol_family::LEAF_CALL | REFLECT_GET_KIND as u16 },
    >()
}

/// `body_native_call_in_lane` of a native that is not in place: the lane's own call of it
/// (`call_native_in_lane`), beside the body's activations where the native allows, else from the
/// frame, so the callbacks it makes run as activations of the lane above the body
/// (`Vm::deferred_callback_in_lane`, `Vm::native_callback_in_lane`) and their returns go back to the
/// native, which returns to the body. `LANE_CALL_COMPLETED` with the value in the call's
/// register; `LANE_CALL_LEFT` where the native made the body's activations frames, whose
/// registers then hold it and which continue at the next record; `LANE_CALL_MISSED` where the
/// native is not one the lane calls or raised (the error stashed in `Vm::lane_raised` for the
/// general path, as `lane_body_value_step`'s).
fn body_native_out_in_lane(
    cx: *mut LaneContext,
    call: &super::body_forms::BodyCall,
    native: Native,
    (callee, receiver): (Value, Value),
    args: &[Value],
) -> u64 {
    use crate::compiled::{LANE_CALL_COMPLETED, LANE_CALL_LEFT};
    let ip = call.ip;
    // An array callback method's callbacks are activations of the lane (`begin_array_iteration_in_lane`).
    if native.is_array_callback()
        && let Some(status) = body_array_iteration_in_lane(cx, ip, native, receiver, args)
    {
        return status;
    }
    let Some(value) = call_native_in_lane(cx, ip, native, callee, receiver, args) else {
        return super::lane_body_stats::miss(
            unsafe { vm(cx) },
            super::lane_body_stats::Miss::NativeNotCompleted,
        );
    };
    // Guest code the native ran may have made the activations frames, whose registers these are.
    let after = unsafe { (*cx).registers };
    concrete_write_call_result(after.0.expose_provenance() as u64, call.site.result, value);
    if after.0 == call.registers.0 {
        return LANE_CALL_COMPLETED;
    }
    unsafe {
        (*cx).callee_resume = following(ip);
        (*cx).callee_entry = (*cx).callee_resume;
        (*cx).callee_acc = Value::UNDEFINED;
    }
    LANE_CALL_LEFT
}
