//! `String.prototype.replace` whose result only `.length` reads.
use quench_runtime::staged::Arenas;
use super::native_calls::{in_place_site, kept_outcome, window_at};
use super::*;
use quench_runtime::staged::Concrete;
use quench_runtime::staged::call_native::{InPlaceBody, InPlaceCall, step_in_place_call_of};

/// The replacement's length in place of the call, or `None` where `native_call_miss` takes the call.
fn replace_length_step(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    i: &LaneInstruction,
    view: Carried,
) -> Option<Resumed> {
    let (vm, callee) = (unsafe { vm(cx) }, r.get(Register::from_raw(i.b)));
    if !matches!(vm.function_record(callee), Some(record) if matches!(record.kind(), FunctionKind::Native(Native::StringReplace))) {
        return None;
    }
    let body = replace_length_run(cx, r, ip, i, callee)?;
    // The call's allocations may make a collection due, which the lane's safepoints take.
    note_allocation(vm);
    if let Some(error) = body.raised {
        vm.lane.completion.raise(error);
        return Some(Resumed::Exit(exit(cx, LaneExit::At((ip) as usize))));
    }
    Some(Resumed::At(r, following(following(ip)), Carried::script_in(cx, view)))
}

/// Runs the in-place length of `callee`'s replacement under the call site's read, or `None` where the call
/// neither produced a length nor raised.
fn replace_length_run<'a>(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    i: &'a LaneInstruction,
    callee: Value,
) -> Option<ReplaceLength<'a>> {
    // SAFETY: the site's next record is the `GetField` that reads this result.
    let read = unsafe { &*following(ip) };
    let site = InPlaceCall { result: Register::from_raw(read.a), ..in_place_site(i) };
    let mut body = ReplaceLength { cx, i, raised: None };
    let registers = r.0.expose_provenance() as u64;
    let length = step_in_place_call_of(&mut read_stage(cx), &mut body, registers, callee.to_bits(), site, ());
    (length.is_some() || body.raised.is_some()).then_some(body)
}

miss_projection! {
    /// A `Call` site whose callee was `String.prototype.replace` and whose result only the
    /// `GetField "length"` right after it reads, dead after that read (`native_call_handler`'s
    /// `length_only`): the length of the replacement without building it
    /// (`Vm::steady_string_replace_length`), in the read's result register, the read skipped.
    /// Any other callee, or a call whose proof does not hold, takes `native_call_miss`, whose
    /// result the following `GetField` then reads as itself.
    #[inline(never)]
    fn string_replace_length_miss<>(cx, r, ip, i, view)
        chain [ let Some(res) = replace_length_step(cx, r, ip, i, view), else sibling!(native_call_miss); resume res ]
}

/// The in-place body of `string_replace_length_miss`: the replacement's length without building it
/// (`Vm::steady_string_replace_length`); an error it raises is kept in `raised`.
struct ReplaceLength<'a> {
    cx: *mut LaneContext,
    i: &'a LaneInstruction,
    raised: Option<JsError>,
}

impl InPlaceBody<Concrete<Arenas>> for ReplaceLength<'_> {
    fn in_place_value(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        receiver: u64,
        arguments: u64,
        _miss: (),
    ) -> Option<u64> {
        let count = usize::from(ImmediateLayout::argument_count(self.i.imm()));
        // SAFETY: `step_in_place_call_of`'s window; the running lane's context, whose program
        // outlives the run.
        let (args, vm, code) =
            unsafe { (window_at(arguments, count), vm(self.cx), &*(*self.cx).code) };
        let outcome = vm.steady_string_replace_length(
            code,
            Native::StringReplace,
            Value::from_bits(receiver),
            args,
        );
        kept_outcome(&mut self.raised, outcome)
    }
}

/// The handler of a `String.prototype.replace` site whose result only `.length` reads
/// (`native_call_handler`): `string_replace_length_miss`.
pub(crate) fn replace_length_handler() -> LaneRow {
    lane_row!(string_replace_length_miss)
}

/// The record after a `Call`'s that reads its result (`length_read`).
const CALL_READ_RECORD: usize = 1;
/// The record after that read, where liveness must show the call's result dead.
const AFTER_CALL_READ: usize = CALL_READ_RECORD + 1;

/// Whether the `Call` record `i` at `ip` returns into the base of the `GetField "length"`
/// right after it, which nothing reads the string again after (`native_call_handler`'s
/// `length_only`): the site may answer the call with that length alone. Proved once, when the
/// site resolves its native.
pub(crate) fn length_read(cx: *mut LaneContext, ip: Ip, i: &LaneInstruction) -> bool {
    let vm = unsafe { vm(cx) };
    // SAFETY: the context's program outlives the lane run.
    let code = unsafe { &*(*cx).code };
    let function = running_function_in_lane(cx);
    let body = code.function(function as usize);
    // SAFETY: `ip` is a record of the running view, which starts at the context's base.
    let pc = unsafe { record_pc(cx, ip) };
    let read = pc + CALL_READ_RECORD;
    let Some(packed) = body.code.get(read) else {
        return false;
    };
    let field = body.widened(*packed);
    let result = quench_runtime::bytecode::Register::from_raw(i.a & quench_runtime::bytecode::REGISTER_MASK);
    let looks_up =
        field.op().immediate_role() == quench_runtime::bytecode::ImmediateRole::FieldLookup;
    let reads_length = looks_up
        && match field.field_lookup() {
            Some(quench_runtime::bytecode::FieldLookup::Atom { atom, base, .. }) => {
                atom == vm.atom.length && base.register_index() == Some(result)
            }
            _ => false,
        };
    if !quench_runtime::staged::reads_named_field(field.op())
        || field.result_flags() != 0
        || !reads_length
        || !quench_runtime::bytecode::entered_only_by_fallthrough(body, read)
    {
        return false;
    }
    // The read takes the string's place, so no other use can observe it; else liveness must
    // show nothing reads the call's result after it.
    field.result_register() == result || result_dead_after_read(code, function, pc, result)
}

/// Whether nothing reads register `result` after the record `AFTER_CALL_READ` past the call at
/// `pc` of `function`, by the function's liveness.
fn result_dead_after_read(
    code: &ResidualProgram,
    function: u32,
    pc: usize,
    result: quench_runtime::bytecode::Register,
) -> bool {
    code.register_root_masks(function)
        .and_then(|masks| masks.get(pc + AFTER_CALL_READ))
        .is_some_and(|after| {
            quench_runtime::compile::liveness::register_dead(after, result.index())
        })
}

/// `RegExp.prototype.exec` or `test`, or `String.prototype.replace` or `match` of a RegExp, made in
/// place when it runs no guest code and raises nothing, so it observes no frame
/// (`Vm::steady_regexp_call`, `Vm::steady_string_replace`); any other such call goes on as
/// `string_or_native_call_in_lane` makes it.
#[inline(never)]
pub(super) fn regexp_call_in_lane(
    cx: *mut LaneContext,
    ip: Ip,
    i: &LaneInstruction,
    native: Native,
    callee: Value,
    receiver: Value,
    args: &[Value],
) -> Option<Value> {
    let Some(result) = steady_regexp_in_lane(cx, i, native, receiver, args) else {
        return string_or_native_call_in_lane(cx, ip, native, callee, receiver, args);
    };
    match result {
        Ok(value) => Some(value),
        Err(error) => {
            unsafe { vm(cx) }.lane.completion.raise(error);
            None
        }
    }
}

/// The steady call of `regexp_call_in_lane` at the call record `i` (`Vm::steady_regexp_call`, `Vm::steady_string_replace`,
/// `Vm::steady_string_match`), which a compiled body's native call makes too (`body_native_call_in_lane`); `None` for any other.
#[inline]
pub(crate) fn steady_regexp_in_lane(
    cx: *mut LaneContext,
    i: &LaneInstruction,
    native: Native,
    receiver: Value,
    args: &[Value],
) -> Option<Result<Value, JsError>> {
    let vm = unsafe { vm(cx) };
    // SAFETY: the context's program outlives the lane run.
    let code = unsafe { &*(*cx).code };
    let result_used = ImmediateLayout::call_result_used_in_lane(i.imm());
    let steady = match (native, args) {
        (Native::StringReplace, _) => {
            vm.steady_string_replace(code, native, receiver, args, result_used)
        }
        (Native::StringMatch, [search, ..]) => {
            vm.steady_string_match(code, receiver, *search, result_used)
        }
        (_, [subject, ..]) => vm.steady_regexp_call(code, native, receiver, *subject, result_used),
        _ => None,
    }?;
    let result = vm.regexp_search_outcome(steady);
    // The call's allocations may make a collection due, which the lane's safepoints take.
    note_allocation(vm);
    Some(result)
}
