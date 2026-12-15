//! Calls the lane answers in place for their common case (else `native_call_miss`), and
//! for-in's step (`listed_for_in_next`, the loop exit's row).
use quench_runtime::staged::Arenas;
use super::getters::{GetterMemo, LaneGetter};
use super::*;
use quench_runtime::staged::Concrete;
use quench_runtime::staged::call_complete::concrete_returns_callee_completion;
use quench_runtime::staged::call_getter::step_getter_call_of;
use quench_runtime::vm::object_get::ordinary_chain::ChainRead;
mod body_natives;
mod in_place_bodies;
mod in_place_handlers;
mod lane_bodies;
mod math_calls;
pub(crate) use body_natives::body_native_call_in_lane;
pub(crate) use in_place_bodies::in_place_row_value;
use in_place_handlers::IN_PLACE_HANDLERS;
use lane_bodies::SteadyLane;
pub(crate) use lane_bodies::{MathLane, kept_outcome};
use math_calls::{MATH_ROWS, math_handler};
pub(crate) use math_calls::{
    install_math_field_call, math_field_call_handlers, math_miss_of, math_row_resume,
};

/// Look up the callee's identity. Each call site decides which natives it can run.
#[inline]
pub(super) fn callee_native(vm: &Vm, callee: Value) -> Option<Native> {
    match vm.function_record(callee)?.kind() {
        FunctionKind::Native(native) => Some(native),
        _ => None,
    }
}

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
        const fn builtin_handler(row: u8) -> LaneRow {
            match row { $($row => protocol_handler::<{ quench_runtime::bytecode::index::CALL }, ACC_NONE, { protocol_family::LEAF_CALL | (BUILTIN_KIND | $row) as u16 }>(),)* _ => call_row::<{ protocol_family::NATIVE_CALL | protocol_misses::native_call::NATIVE as u16 }>() }
        }
        /// The miss body of builtin row `row` (`leaf_call_miss_of`).
        pub(crate) const fn builtin_miss_of(row: u8) -> LaneRow {
            match row { $($row => lane_row!(builtin_miss::<$row>; $row),)* _ => lane_row!(native_call_miss) }
        }
        /// The builtin rows, whose identity slots come first (`NativeIdentities`).
        const BUILTIN_ROWS: usize = [$($row),*].len();
    };
}
builtin_rows!(
    0 => MapGet, 1 => MapHas, 2 => MapSet, 3 => SetHas, 4 => WeakMapGet, 5 => WeakMapHas,
    6 => WeakSetHas, 7 => StringCharAt, 8 => ArrayIsArray, 9 => StringCharCodeAt, 10 => ArrayPush, 11 => ArrayPop,
    12 => JsonStringify, 13 => DateNow, 14 => RegExpTest, 15 => RegExpExec, 16 => StringCodePointAt,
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
    "native row index must fit in a byte"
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

/// Only handlers in the populated prefix can request a native.
const fn in_place_row_native(row: u8) -> Native {
    assert!((row as usize) < IN_PLACE_ROWS);
    Native::from_discriminant(IN_PLACE_ROW_NATIVES.0[row as usize]).unwrap()
}

/// The lean row handler of `native`, where it runs no guest code.
fn in_place_handler(native: Native) -> Option<LaneRow> {
    IN_PLACE_HANDLERS
        .get(IN_PLACE_ROW_OF[native as usize] as usize)
        .copied()
}

use quench_runtime::vm::engine_types::IDENTITY_SLOTS;
const _: () = assert!(
    BUILTIN_ROWS + MATH_ROWS + IN_PLACE_ROWS == IDENTITY_SLOTS,
    "set engine_types::IDENTITY_SLOTS to the rows"
);

/// The identity slot of an admitted lean row.
const fn in_place_slot(row: u8) -> usize {
    BUILTIN_ROWS + MATH_ROWS + row as usize
}

/// The identity slot of Math row `row`.
const fn math_slot(row: u8) -> usize {
    BUILTIN_ROWS + row as usize
}

/// A native identity slot's proof, past its compare: whether `callee`'s record is `native`'s, which the slot
/// then holds until the generation ends.
#[cold]
#[inline(never)]
fn prove_native_identity(vm: &mut Vm, callee: Value, slot: usize, native: Native) -> bool {
    let proved = callee_is_native(vm, callee, native);
    if proved {
        vm.lane_stack.resolved.native_identities.0[slot] = callee.to_bits();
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

/// The steady call of builtin row `ROW` at `ip` (`builtin_miss`): the native's value completes the call in
/// place, the record after it continuing. `None` where the call declines, which `native_call_miss` takes.
fn builtin_call_resumed<const ROW: u8>(cx: *mut LaneContext, r: Registers, ip: Ip, i: &LaneInstruction) -> Option<Resumed> {
    let receiver = r.get(Register::from_raw(i.c));
    let mut body = SteadyLane::<ROW> { cx, i, raised: None };
    let called = in_place_call(cx, r, i, ROW as usize, const { row_native(ROW) }, &mut body);
    let vm = unsafe { vm(cx) };
    // A steady case may allocate; a due collection runs at the lane's next safepoint.
    if let Some(error) = body.raised {
        // An error a RegExp method's steady call raised completes as `native_call_miss`'s does.
        note_allocation(vm);
        vm.lane.completion.raise(error);
        return Some(native_complete_in_lane(cx, ip, i, None));
    }
    if called.is_none() {
        return None;
    }
    note_allocation(vm);
    if const { matches!(row_native(ROW), Native::ArrayPush | Native::ArrayPop) } {
        quicken_ordinary_native::<ROW>(cx, ip, receiver);
    }
    Some(Resumed::At(r, following(ip), Carried::script(cx)))
}

/// Quickens the `Call` record at `ip`, which called the native of builtin row `ROW` on `receiver`, to its proved
/// row once `receiver` proves ordinary elements (`prove_ordinary_elements`). The record rests on that fact: it
/// subscribes to INTEGRITY (`subscribe_integrity`), and each edge that breaks the fact returns it to its builtin
/// call row (`retiring_hint`).
#[cold]
#[inline(never)]
fn quicken_ordinary_native<const ROW: u8>(cx: *mut LaneContext, ip: Ip, receiver: Value) {
    // SAFETY: `cx` is the running lane's context, whose views live for the run.
    let (vm, views) = unsafe { (vm(cx), &*(*cx).views) };
    let Some(proof) = crate::dispatch_fast::proof::sites::prove_ordinary_elements(vm, receiver) else {
        return;
    };
    let function = crate::dispatch_fast::running_function_in_lane(cx);
    let Some(view) = views
        .get(function as usize)
        .and_then(crate::dispatch_fast::program_store::derived_lane_view)
    else {
        return;
    };
    // SAFETY: `ip` is a record of the running view.
    let pc = unsafe { crate::dispatch_fast::this_trust::record_pc(cx, ip) } as u32;
    let hint: std::rc::Rc<dyn quench_runtime::code_dependencies::DependentCode> =
        view.retiring_hint(pc, builtin_handler(ROW));
    if !quench_runtime::tier_surface::subscribe_stamps(&[quench_runtime::code_dependencies::integrity_stamp()], &hint) {
        return;
    }
    requicken(
        cx,
        ip,
        lane_row!(builtin_proved::<ROW>; ROW),
        crate::dispatch_fast::rewrite::Why::quicken(proof),
    );
}

/// The steady case of a proved builtin call (`builtin_proved`): `Vm::array_push_proved_dense` or `array_pop_proved`,
/// which check no element, the receiver's ordinary-elements proof being the row's.
struct ProvedLane<'a, const ROW: u8> {
    cx: *mut LaneContext,
    i: &'a LaneInstruction,
}

impl<const ROW: u8> quench_runtime::staged::call_native::InPlaceBody<Concrete<Arenas>> for ProvedLane<'_, ROW> {
    #[inline(always)]
    fn in_place_value(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        receiver: u64,
        arguments: u64,
        _miss: (),
    ) -> Option<u64> {
        let count = usize::from(ImmediateLayout::argument_count(self.i.imm()));
        // SAFETY: `in_place_call`'s window; the running lane's context.
        let (args, vm) = unsafe { (window_at(arguments, count), vm(self.cx)) };
        let receiver = Value::from_bits(receiver);
        match const { row_native(ROW) } {
            Native::ArrayPush => vm.array_push_proved_dense(receiver, args),
            Native::ArrayPop => vm.array_pop_proved(receiver),
            _ => None,
        }
        .map(Value::to_bits)
    }
}

/// The steady call of a proved builtin row `ROW` at `ip`: `ProvedLane`'s value in place, then the record after it.
fn builtin_proved_resumed<const ROW: u8>(cx: *mut LaneContext, r: Registers, ip: Ip, i: &LaneInstruction) -> Option<Resumed> {
    let mut body = ProvedLane::<ROW> { cx, i };
    in_place_call(cx, r, i, ROW as usize, const { row_native(ROW) }, &mut body)?;
    // SAFETY: the running lane's context.
    note_allocation(unsafe { vm(cx) });
    Some(Resumed::At(r, following(ip), Carried::script(cx)))
}

miss_projection! { @script
    /// A `Call` site whose native of builtin row `ROW` its receiver's ordinary-elements proof quickened
    /// (`quicken_ordinary_native`): the proved steady call (`builtin_proved_resumed`). Any other case, a
    /// receiver the proved call declines or a callee that is not the native, takes `builtin_miss`, the checked call.
    pub(crate) fn builtin_proved<ROW: u8>(cx, r, ip, i, view) chain [
        let Some(resumed) = builtin_proved_resumed::<ROW>(cx, r, ip, i), else sibling!(builtin_miss::<ROW>);
        resume resumed
    ]
}

miss_projection! { @script
    /// A `Call` site whose callee was the native of builtin row `ROW` (`native_call_handler`): the
    /// native's in-place call (`in_place_call`: its admission, the staged `guard::same_word`), then that call in its
    /// steady case (`Vm::steady_native_value`). Any other callee or case takes
    /// `native_call_miss`.
    pub(crate) fn builtin_miss<ROW: u8>(cx, r, ip, i, view) chain [
        let Some(resumed) = builtin_call_resumed::<ROW>(cx, r, ip, i), else sibling!(native_call_miss);
        resume resumed
    ]
}

/// The lean row `ROW`'s in-place call at `ip` (`lane_call_in_place`): the native's body over the call's window,
/// then the record after it. `None` where the callee or case declines, which `native_call_miss` takes.
fn lane_call_in_place_resumed<const ROW: u8>(cx: *mut LaneContext, r: Registers, ip: Ip, i: &LaneInstruction) -> Option<Resumed> {
    // SAFETY: the context's program outlives the lane run.
    let mut body = InPlaceLane::<ROW> { cx, code: unsafe { &*(*cx).code }, callee: r.get(Register::from_raw(i.b)), count: usize::from(ImmediateLayout::argument_count(i.imm())) };
    if in_place_call(cx, r, i, const { in_place_slot(ROW) }, const { in_place_row_native(ROW) }, &mut body).is_none() {
        return None;
    }
    // An in-place body may allocate; a due collection runs at the lane's next safepoint.
    note_allocation(unsafe { vm(cx) });
    Some(Resumed::At(r, following(ip), Carried::script(cx)))
}

miss_projection! { @script
    /// A `Call` site whose callee was the native of lean row `ROW` (`in_place_rows`): the
    /// native's admission (`in_place_call`, one compare of the callee word), then its in-place
    /// body over the call's window, read where it lies, and the value stored to the call's
    /// register: the steps `native_call_miss` reaches through `native_value_in_lane` for this
    /// native, in the same order, without its dispatch. Any other callee or case takes
    /// `native_call_miss`, which tries the same body again and then calls the native.
    fn lane_call_in_place<ROW: u8>(cx, r, ip, i, view) chain [
        let Some(resumed) = lane_call_in_place_resumed::<ROW>(cx, r, ip, i), else sibling!(native_call_miss);
        resume resumed
    ]
}

/// The in-place call `i` of `native`, identity slot `slot`, by the shared step the b-jit's builtin rows
/// run (`call_native::step_in_place_call_of`): the callee admitted against the identity the lane proved,
/// `body` over the window where it lies, the result stored. A callee the slot does not hold yet is proved
/// once (`prove_native_identity`) first. `None`, having written nothing, for any other.
#[inline(always)]
fn in_place_call<B: quench_runtime::staged::call_native::InPlaceBody<Concrete<Arenas>>>(
    cx: *mut LaneContext,
    r: Registers,
    i: &LaneInstruction,
    slot: usize,
    native: Native,
    body: &mut B,
) -> Option<u64> {
    let vm = unsafe { vm(cx) };
    // A callee the slot does not hold yet is proved first, out of line (`prove_native_identity`).
    let (callee, held) = (r.get(Register::from_raw(i.b)), vm.lane_stack.resolved.native_identities.0[slot]);
    let identity = if callee.to_bits() == held {
        held
    } else if prove_native_identity(vm, callee, slot, native) {
        callee.to_bits()
    } else {
        return None;
    };
    quench_runtime::staged::call_native::step_in_place_call_of(
        &mut read_stage(cx),
        body,
        r.0.expose_provenance() as u64,
        identity,
        in_place_site(i),
        (),
    )
}

/// The registers an in-place call at `i` reads and writes (`call_native::InPlaceCall`).
pub(crate) fn in_place_site(
    i: &LaneInstruction,
) -> quench_runtime::staged::call_native::InPlaceCall {
    quench_runtime::staged::call_native::InPlaceCall {
        callee: Register::from_raw(i.b),
        receiver: Register::from_raw(i.c),
        arguments: ImmediateLayout::call_window_base(i.imm()),
        result: Register::from_raw(i.a),
    }
}

/// The window of `count` values at the address `arguments`.
///
/// # Safety
/// `arguments` is a window of registers of the running function, which no in-place body moves.
#[inline(always)]
pub(crate) unsafe fn window_at<'a>(arguments: u64, count: usize) -> &'a [Value] {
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

impl<const ROW: u8> quench_runtime::staged::call_native::InPlaceBody<Concrete<Arenas>>
    for InPlaceLane<'_, ROW>
{
    #[inline(always)]
    fn in_place_value(
        &mut self,
        _stage: &mut Concrete<Arenas>,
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
            vm.programs
                .note_js_jit_dataview_float64(native == Native::DataViewSetFloat64);
            return Some(value.to_bits());
        }
        vm.in_place_native_value_inline(self.code, native, self.callee, receiver, args)
            .map(Value::to_bits)
    }
}

/// The handler a `Call` site whose callee resolved to `native` takes from then on
/// (`resolved_call_form`): a native whose common case the lane makes in place has its
/// own handler, which tests the callee's identity once and hands any other call to
/// `native_call_miss`, the handler of every other native. A call returning its result
/// completes its caller, which only `native_call_miss` makes. A `String.prototype.replace` whose
/// result only the `GetField "length"` after it reads (`length_only`, asked only there) takes
/// the replacement's length without building it (`regexp_calls::replace_length_handler`).
pub(crate) fn native_call_handler(
    native: Native,
    i: &LaneInstruction,
    length_only: impl FnOnce() -> bool,
) -> LaneRow {
    if concrete_returns_callee_completion(Register::from_raw(i.a)) {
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
            { quench_runtime::bytecode::index::CALL },
            ACC_NONE,
            { protocol_family::ENTRY | protocol_misses::entry::CALL_MATH as u16 },
        >(),
        native if native.is_array_callback() => array_callback_handler(),
        _ => call_row::<
            { protocol_family::NATIVE_CALL | protocol_misses::native_call::NATIVE as u16 },
        >(),
    }
}

/// The handler of an array callback method's call site (`call_array_callback_miss`).
fn array_callback_handler() -> LaneRow {
    protocol_handler::<
        { quench_runtime::bytecode::index::CALL },
        ACC_NONE,
        { protocol_family::ENTRY | protocol_misses::entry::CALL_ARRAY_CALLBACK as u16 },
    >()
}

/// The window register a reflected get's receiver sits in, after its target and key.
const REFLECT_GET_RECEIVER: usize = 2;

/// The continuation of `Reflect.get`'s call at `ip` (`reflect_get_miss`), read once along an ordinary chain
/// (`Vm::reflect_chain_read`): a data value or an absent key completes the call in place, an accessor
/// with a getter is that getter's activation with the receiver argument as `this` (`step_getter_call_of`
/// over `LaneGetter`), whose completion is the call's value; any other call is the native's
/// (`native_call_value_in_lane`).
fn reflect_get_resumed(cx: *mut LaneContext, r: Registers, ip: Ip, i: &LaneInstruction) -> Resumed {
    let vm = unsafe { vm(cx) };
    // SAFETY: the window is registers of the running function, read before anything runs.
    let window = unsafe { call_window_in_lane(r, i) };
    if concrete_returns_callee_completion(Register::from_raw(i.a)) && !returning_call_admitted(cx) {
        return Resumed::Exit(exit(cx, LaneExit::At((ip) as usize)));
    }
    let read = match window {
        [target, key, ..] => vm
            .reflect_chain_read(*target, *key)
            .map(|read| (read, window.get(REFLECT_GET_RECEIVER).copied().unwrap_or(*target))),
        _ => None,
    };
    match read {
        Some((ChainRead::Value(value), _)) => native_complete_in_lane(cx, ip, i, Some(value)),
        Some((ChainRead::Absent, _)) => native_complete_in_lane(cx, ip, i, Some(Value::UNDEFINED)),
        Some((ChainRead::Getter(Some(getter)), receiver)) if !getter.is_undefined() => {
            // A call's getter completes only through its activation: no answer in place, none memoized.
            let mut call = LaneGetter::new(cx, (r, ip), i, GetterMemo::Off);
            match step_getter_call_of(&mut read_stage(cx), &mut call, getter, receiver, false) {
                Ok((registers, base)) => Resumed::At(registers, base, Carried::script(cx)),
                Err(next) => Resumed::Exit(next),
            }
        }
        _ => native_call_value_in_lane(cx, r, ip, i, Native::ReflectGet).map_or_else(|resumed| resumed, |value| native_complete_in_lane(cx, ip, i, value)),
    }
}

miss_projection! {
    /// `native_call_miss` of `Reflect.get`: the call's continuation (`reflect_get_resumed`).
    #[inline(never)]
    pub(crate) fn reflect_get_miss<>(cx, r, ip, i, view) chain [
        resume reflect_get_resumed(cx, r, ip, i)
    ]
}

/// The handler of a `Reflect.get` call site (`native_call_miss`'s sibling).
pub(crate) fn reflect_get_call_handler() -> LaneRow {
    protocol_handler::<
        { quench_runtime::bytecode::index::CALL },
        ACC_NONE,
        { protocol_family::LEAF_CALL | REFLECT_GET_KIND as u16 },
    >()
}
