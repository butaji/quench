//! Abstract calls resolve the target once, including native forwarding and constructors.

use super::abstract_frame::{AbstractFrame, Effect, Slot};
use super::abstract_host::callbacks;
use super::abstract_objects::{ELEMENTS, Position, TIME_VALUE};
use super::abstract_program::{Calls, closures};
use super::abstract_stage::Abstract;
use super::edge_checks::parameter_entry;
use super::{Allocation, Frame, Invocation};
use crate::staged::{CallKind, Stage};

mod elements;
mod heritage;
mod passed;
mod site;
mod super_call;
use crate::bytecode::Register;
use crate::heap::Native;
use crate::staged::program_set::ProgramSet;
use crate::typed_ir::{Lattice, Type};
use crate::vm::native_rows::Made;
use elements::array_elements;
pub(super) use passed::Passed;
pub(super) use super_call::realize_super;

/// A call as the solve resolves it: the caller and its position, the callee's value or the
/// function the record names, and the receiver it binds (`None` for a construction's).
struct Call {
    caller: u32,
    at: (u32, u32),
    entry_edge: Option<super::abstract_bindings::DirectEdge>,
    callee: Slot,
    known: Option<u32>,
    this: Option<Slot>,
    /// The bindings of one instance every path to the call stored (`AbstractFrame::stored`).
    stored: Vec<super::abstract_bindings::Stored>,
}

/// Writes the join of the call's returns and retains its resolved target for specialization. The
/// caller's own file decodes its host rows and argument windows.
#[cold]
pub(super) fn realize(
    (stage, calls): (&mut Abstract, &mut Calls),
    set: &ProgramSet<'_>,
    (caller, frame): (u32, &mut AbstractFrame),
    (site, array): (Invocation, Option<Register>),
) -> Effect {
    let source = calls.source(caller);
    let mut call = Call::at(stage, (caller, frame), &site);
    let passed = match array {
        Some(register) => stage.listed(frame.slot(register)),
        None => passed(stage, calls, set, (caller, frame), &site),
    };
    if let Some((effect, record)) = call.view(stage, set, &site, array, &passed) {
        frame.write(stage, site.result, record.value, record.ty);
        return effect;
    }
    stage.leak(passed.values().chain(call.this));
    let direct = array.is_none() && !site.forwards && call.this.is_some();
    let parsed = direct
        .then(|| direct_result(stage, set, (frame, source), &call, &site, &passed))
        .flatten();
    let (effect, result) = parsed.unwrap_or_else(|| {
        let positional = direct || (array.is_some() && !passed.listed.is_empty());
        let args = positional.then_some(passed.listed.as_slice());
        let effect = calls
            .resolve(stage, &mut call.known, call.callee, args)
            .unwrap_or_else(|| stage.call_effect(call.callee, &passed.listed, direct));
        (effect, invoke((stage, calls), set, call, passed))
    });
    frame.write(stage, site.result, result.value, result.ty);
    site::constructed_effect(stage, &site, array, effect, result)
}

/// The answer of a direct call, where the host answers it: a host function's, a `Math` function's or
/// an input read's.
#[cold]
fn direct_result(
    stage: &mut Abstract,
    set: &ProgramSet<'_>,
    (frame, source): (&mut AbstractFrame, u32),
    call: &Call,
    site: &Invocation,
    passed: &Passed,
) -> Option<(Effect, Slot)> {
    stage.call(CallKind::Host);
    let (program, _) = set.function(source);
    frame
        .host_call(stage, set, source, call.callee, site, &passed.listed)
        .or_else(|| stage.math_result(frame, call.callee, site, &passed.listed, program))
        .or_else(|| stage.input_slice(frame.at, call.callee, call.this?, &passed.listed))
}

/// The call `call` on `passed`: a realm native's by its row's effect, else the closures its
/// callee names. Calling `null` or `undefined` raises: nothing is handed on or returned.
#[cold]
fn invoke(
    (stage, calls): (&mut Abstract, &mut Calls),
    set: &ProgramSet<'_>,
    call: Call,
    passed: Passed,
) -> Slot {
    if call.known.is_none() && call.callee.ty.is_subtype(Type::NULLISH) {
        return Slot::UNSET;
    }
    if call.this.is_some()
        && let Some(result) = stage.host_result(call.callee, passed.values())
    {
        return result;
    }
    if let Some(made) = stage.made(call.callee) {
        return realm_construction(stage, &call, (made, &passed));
    }
    match stage.natives(call.callee) {
        Some(natives) => native_call((stage, calls), set, call, (&natives, passed)),
        None => script_call((stage, calls), set, call, passed),
    }
}

/// Enters each of `callees` from `caller` with receiver `this` and the values `passed`: the join
/// of what they return.
#[cold]
fn enter(
    (stage, calls): (&mut Abstract, &mut Calls),
    set: &ProgramSet<'_>,
    (call, this, passed): (&Call, Slot, &Passed),
    callees: Vec<u32>,
) -> Slot {
    let mut returned = Slot::UNSET;
    for callee in callees {
        let source = calls.source(callee);
        stage.observe_summary(source, callee, call.entry_edge);
        let edge = stage.closed().then_some(call.at);
        let mut entry = entered(
            stage,
            (set.record(source), source),
            (this, passed),
            |stage, parameter, value| match edge {
                Some(at) => parameter_entry(stage, calls, set, source, (parameter, value), at),
                None => value,
            },
        );
        entry.stored.extend_from_slice(&call.stored);
        calls.enter(stage, set, callee, entry);
        calls.pass_extras(stage, set, callee, passed);
        let callers = &mut calls.callers[callee as usize];
        if !callers.contains(&call.caller) {
            callers.push(call.caller);
        }
        returned = returned.join(stage, calls.returned[callee as usize]);
    }
    returned
}

/// A call or construction of a realm constructor that runs no guest code: a fresh record of the
/// call's site, linked to the constructor's prototype, holding the values passed as its
/// elements, or for a lone Number, the holes of its length (`Array`, `elements::array_elements`);
/// for `Object`, its object argument where it may be one; for `Date`, a record holding its time
/// value, a Number (called, a String).
#[cold]
fn realm_construction(stage: &mut Abstract, call: &Call, (made, passed): (Made, &Passed)) -> Slot {
    // `Date()` called answers a String of the time now, its arguments unread.
    if made == Made::Time && call.this.is_some() {
        return Slot::of_type(Type::language(crate::ValueType::String));
    }
    let record = stage.constructed(call.at, call.callee);
    match made {
        Made::Elements => {
            array_elements(stage, record, passed);
            record
        }
        Made::Wraps if !passed.at(0).ty.is_subtype(Type::IMMEDIATE) => {
            let joined = record.join(stage, passed.at(0));
            Slot {
                ty: super::abstract_objects::object_types(),
                ..joined
            }
        }
        Made::Time => {
            stage.converted(passed.values());
            let number = Slot::of_type(Type::NUMBER);
            stage.named_store(record, TIME_VALUE, number);
            stage.definite_fields(record, &[TIME_VALUE]);
            record
        }
        // `new Error(message)` and a plain `Error(message)` both make the record: the realm's Error constructors make one
        // whatever the receiver, and a missing message is the empty string (`abstract_errors::message_of`).
        Made::Error(class) => stage.error_construction(record, class, passed.at(0)),
        Made::Wraps | Made::Opaque => record,
    }
}

/// A call of the closures `call` names: each entered, the result what they return (a
/// construction's, its receiver where they return no object); released where its callee names
/// anything else.
#[cold]
fn script_call(
    (stage, calls): (&mut Abstract, &mut Calls),
    set: &ProgramSet<'_>,
    call: Call,
    passed: Passed,
) -> Slot {
    // A call of `null`, `undefined` or nothing at all raises before any callee runs: it hands nothing on.
    if call.known.is_none()
        && (call.callee == Slot::UNSET || call.callee.ty.is_subtype(Type::NULLISH))
    {
        return Slot::UNSET;
    }
    let Some(callees) = callees(stage, call.callee, call.known).filter(|known| !known.is_empty())
    else {
        return released(stage, &call, &passed);
    };
    // A callee that may also be a value no site names (any word, a realm member) may be code the
    // solve does not see: what the call hands is released besides.
    let unseen = call.known.is_none() && !super::abstract_objects::records(stage, call.callee);
    let unseen = match unseen {
        true => released(stage, &call, &passed),
        false => Slot::UNSET,
    };
    let this = call.this.unwrap_or_else(|| {
        let record = stage.constructed(call.at, call.callee);
        let atoms = calls.common_fields(set, &callees);
        stage.definite_fields(record, &atoms);
        record
    });
    let returned = enter((stage, calls), set, (&call, this, &passed), callees);
    let made = match call.this {
        Some(_) => returned,
        None => constructed(stage, this, returned),
    };
    made.join(stage, unseen)
}

/// A call of realm natives, by the effect their rows state: `call` and `apply` call their
/// receiver; a `Math` function of Numbers answers a Number, reading its arguments only as Numbers
/// (an object argument's `valueOf` runs, so it is released); `push` and `unshift` add their
/// arguments to the receiver's elements and answer the length; `pop` and `shift` answer one of
/// its elements or `undefined`. Any other native, or a construction, is code the solve does not see.
#[cold]
fn native_call(
    (stage, calls): (&mut Abstract, &mut Calls),
    set: &ProgramSet<'_>,
    call: Call,
    (natives, passed): (&[Native], Passed),
) -> Slot {
    let all = |rule: fn(Native) -> bool| natives.iter().all(|native| rule(*native));
    let Some(receiver) = call.this else {
        return released(stage, &call, &passed);
    };
    let forwarded = match (all(Native::forwards), all(Native::forwards_list)) {
        (true, _) => Some(passed.shifted()),
        (_, true) => Some((passed.at(0), stage.listed(passed.at(1)))),
        _ => None,
    };
    if let Some((this, passed)) = forwarded {
        let call = Call {
            callee: receiver,
            known: None,
            this: Some(this),
            ..call
        };
        return invoke((stage, calls), set, call, passed);
    }
    if let Some(callback) = callbacks::of(natives) {
        return callback_call((stage, calls), set, call, (receiver, callback), &passed);
    }
    heritage::prototype_effect(stage, natives, &passed)
        .or_else(|| native_effect(stage, natives, receiver, &passed))
        .unwrap_or_else(|| released(stage, &call, &passed))
}

/// A native that calls a callback argument: the callback is called as a call site of the
/// native's receiver, with the arguments the native passes it, and the native answers from what it returned.
#[cold]
fn callback_call(
    (stage, calls): (&mut Abstract, &mut Calls),
    set: &ProgramSet<'_>,
    call: Call,
    (receiver, callback): (Slot, callbacks::Callback),
    passed: &Passed,
) -> Slot {
    let (callee, this, arguments) = callbacks::arguments(stage, callback, receiver, passed);
    let at = call.at;
    let call = call.callback(callee, this);
    let returned = script_call((stage, calls), set, call, arguments);
    callbacks::answer(stage, callback, (receiver, at), returned)
}

/// The number a native answers: any Number.
fn numeric_slot() -> Slot {
    Slot {
        ty: Type::NUMBER,
        ..Slot::ANY
    }
}

/// What natives answer by the effect their rows state; `None` where no row states one.
#[cold]
fn native_effect(
    stage: &mut Abstract,
    natives: &[Native],
    receiver: Slot,
    passed: &Passed,
) -> Option<Slot> {
    let all = |rule: fn(Native) -> bool| natives.iter().all(|native| rule(*native));
    if all(Native::is_math_function) {
        return Some(math_answer(stage, passed));
    }
    if all(Native::adds_elements) {
        return Some(adds_elements(stage, receiver, passed));
    }
    if all(Native::joins_elements) {
        return Some(joins_elements(stage, receiver, passed));
    }
    if all(Native::answers_time_value) && stage.time_value(receiver) {
        return Some(numeric_slot());
    }
    // A native that takes an element out (`pop`, `shift`) shrinks its receiver.
    all(Native::takes_element).then(|| takes_element(stage, receiver))
}

/// A `Math` function of Numbers answers a Number; any other argument is released to code the solve does not see.
fn math_answer(stage: &mut Abstract, passed: &Passed) -> Slot {
    stage.release(
        passed
            .values()
            .filter(|slot| !slot.ty.is_subtype(Type::NUMBER)),
    );
    numeric_slot()
}

/// `push` and `unshift` add their arguments to the receiver's elements and answer the length.
fn adds_elements(stage: &mut Abstract, receiver: Slot, passed: &Passed) -> Slot {
    for argument in passed.listed.iter().copied() {
        stage.named_store(receiver, ELEMENTS, argument);
    }
    numeric_slot()
}

/// `join` answers a String of the receiver's elements and its separator.
fn joins_elements(stage: &mut Abstract, receiver: Slot, passed: &Passed) -> Slot {
    let elements = stage.element_of(receiver);
    stage.converted([elements, passed.at(0)]);
    Slot::of_type(Type::language(crate::ValueType::String))
}

/// `pop` and `shift` answer one of the receiver's elements, which they remove.
fn takes_element(stage: &mut Abstract, receiver: Slot) -> Slot {
    stage.holed(receiver);
    stage.element_of(receiver)
}

/// A call the solve cannot resolve: its callee, receiver and arguments are handed to code it does
/// not see (`Abstract::release`), and it returns any word.
#[cold]
fn released(stage: &mut Abstract, call: &Call, passed: &Passed) -> Slot {
    // Unseen code can replace %ArrayIteratorPrototype%.next without
    // receiving a reference to any of the arrays whose iteration it changes.
    if !stage.objects.unknown_array_iteration {
        stage.objects.unknown_array_iteration = true;
        stage.changed(super::abstract_program::Location::ArrayIteration);
    }
    stage.release(
        [call.callee]
            .into_iter()
            .chain(call.this)
            .chain(passed.values()),
    );
    Slot::ANY
}

/// A construction's value: its receiver, or what the constructor returns where that may be an
/// object.
fn constructed(stage: &mut Abstract, this: Slot, returned: Slot) -> Slot {
    match returned.ty.is_subtype(Type::IMMEDIATE) {
        true => this,
        false => this.join(
            stage,
            Slot {
                ty: returned.ty.join(this.ty),
                ..returned
            },
        ),
    }
}

/// The functions `value` may be: the function the record names, else the closures every site it
/// names makes; `None` where any site it may name makes no closure.
#[cold]
fn callees(stage: &Abstract, value: Slot, known: Option<u32>) -> Option<Vec<u32>> {
    match known {
        Some(function) => Some(vec![function]),
        None => closures(stage, value),
    }
}

/// The values `site` passes: its registers' in order, then `undefined`; a forwarding call's
/// last is the caller's own arguments, any of the values its calls passed it.
#[cold]
fn passed(
    stage: &mut Abstract,
    calls: &Calls,
    set: &ProgramSet<'_>,
    (caller, frame): (u32, &AbstractFrame),
    site: &Invocation,
) -> Passed {
    let (program, _) = set.function(calls.source(caller));
    let mut registers = site.arguments.registers(&program.method_arguments);
    let mut rest = super::abstract_objects::undefined();
    if site.forwards && registers.next_back().is_some() {
        rest = forwarded(stage, calls, set, (caller, frame));
    }
    let listed = registers.map(|register| frame.slot(register)).collect();
    Passed { listed, rest }
}

/// The values a forwarding call of `caller` passes on past its listed values: what its entry
/// holds for each positional parameter where `entered` placed it, and the extras its own calls
/// passed past its parameters.
#[cold]
fn forwarded(
    stage: &mut Abstract,
    calls: &Calls,
    set: &ProgramSet<'_>,
    (caller, frame): (u32, &AbstractFrame),
) -> Slot {
    let mut rest = super::abstract_objects::undefined().join(stage, calls.extras[caller as usize]);
    let Some(entry) = calls.entries[caller as usize].as_ref() else {
        return rest;
    };
    let function = set.record(calls.source(caller));
    let homes = crate::bytecode::unfold::parameter_homes(function);
    for parameter in (0..function.params).take(function.fixed_parameters()) {
        let value = match parameter_home(&homes, parameter) {
            Some(home) => entry.slots.get(home.index()).copied().unwrap_or(Slot::ANY),
            None => frame.local(stage, parameter),
        };
        rest = rest.join(stage, value);
    }
    rest
}

/// The register parameter `parameter` is held in, `None` where it is a local slot instead. The
/// homes are listed in parameter order.
fn parameter_home(homes: &[(u16, Register)], parameter: u16) -> Option<Register> {
    homes
        .binary_search_by_key(&parameter, |&(at, _)| at)
        .ok()
        .map(|index| homes[index].1)
}

/// The frame `callee` is entered with: each parameter the value `passed` at its position, in its
/// home register or else its local slot, its `this` the call's receiver, and every other register
/// any word. A known caller supplies its parameter check. Released closures and
/// replay of solved calls use the argument directly, without a call table.
#[cold]
pub(super) fn entered(
    stage: &mut Abstract,
    (function, callee): (&crate::bytecode::Function, u32),
    (this, passed): (Slot, &Passed),
    mut check: impl FnMut(&mut Abstract, u16, Slot) -> Slot,
) -> AbstractFrame {
    let mut entry = AbstractFrame::new(usize::from(function.registers), this);
    entry.slots.fill(Slot::ANY);
    let homes = crate::bytecode::unfold::parameter_homes(function);
    for parameter in 0..function.params {
        let index = usize::from(parameter);
        let value = if index < function.fixed_parameters() {
            check(stage, parameter, passed.at(index))
        } else if function.rest_view() {
            super::abstract_objects::undefined()
        } else {
            stage.rest_array(callee, index, passed)
        };
        match parameter_home(&homes, parameter) {
            Some(home) => {
                if let Some(slot) = entry.slots.get_mut(home.index()) {
                    *slot = value;
                }
            }
            None => stage.bind_local(callee, parameter, value),
        }
    }
    entry
}

impl Calls {
    /// Joins what `passed` holds past function `callee`'s parameters into its extras (what a
    /// forwarding call of it passes on), and binds its `arguments` object where it makes one.
    #[cold]
    pub(super) fn pass_extras(
        &mut self,
        stage: &mut Abstract,
        set: &ProgramSet<'_>,
        callee: u32,
        passed: &Passed,
    ) {
        let source = self.source(callee);
        let function = set.record(source);
        let mut extras = passed.rest;
        for slot in passed.listed.iter().skip(function.fixed_parameters()) {
            extras = extras.join(stage, *slot);
        }
        if let Some(slot) = function.arguments_slot {
            stage.bind_arguments(
                (source, slot),
                passed,
                function.arguments_alias_parameters(),
            );
        }
        let before = self.extras[callee as usize];
        let joined = before.join(stage, extras);
        if joined != before {
            self.extras[callee as usize] = joined;
            self.dirty.insert(callee as usize);
        }
    }
}

impl Abstract {
    /// Binds local `slot` of `function` to its `arguments` object: a record of the function's
    /// arguments site holding every value passed as its elements, its `length` a Number. Where
    /// its indices alias the parameters, a write through it may change them unseen: the object is
    /// released, and the values passed with it.
    #[cold]
    fn bind_arguments(&mut self, (function, slot): (u32, u16), passed: &Passed, aliased: bool) {
        let site = self.site_at(Position::Arguments(function), Allocation::Empty);
        let value = self.record_of(site, super::abstract_word::AbstractWord::TOP);
        let record = Slot {
            value,
            ty: Type::language(crate::ValueType::Object),
        };
        for value in passed.values() {
            self.named_store(record, ELEMENTS, value);
        }
        let length = Slot {
            ty: Type::NUMBER,
            ..Slot::ANY
        };
        self.named_store(record, self.objects.length, length);
        if aliased {
            self.release(passed.values().chain([record]));
        }
        self.bind_local(function, slot, record);
    }
}
