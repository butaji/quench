//! The abstract solve's calls: what a call's callee word names, called with the values it
//! passes; a realm native by its row's effect (`call` and `apply` forwarding to their receiver),
//! a realm constructor that runs no guest code by what it makes, and the closures the callee
//! names entered with the call's frame.

use super::abstract_frame::{AbstractFrame, Slot};
use super::abstract_objects::{ELEMENTS, Position, TIME_VALUE};
use super::abstract_program::Calls;
use super::abstract_stage::Abstract;
use super::{Allocation, Arguments, Callee, Frame, Invocation, Receiver};
use crate::bytecode::{Register, ResidualProgram};
use crate::heap::Native;
use crate::typed_ir::Type;
use crate::vm::native_rows::Made;

/// The values a call passes: `listed` in order, then `rest` at every position past them (the
/// elements of an `apply`'s list, `undefined` past a window).
pub(super) struct Passed {
    pub(super) listed: Vec<Slot>,
    pub(super) rest: Slot,
}

impl Passed {
    /// The value at `position`.
    fn at(&self, position: usize) -> Slot {
        self.listed.get(position).copied().unwrap_or(self.rest)
    }

    /// The first value, and the values past it: what a forwarding native binds as `this`, and
    /// the arguments it passes on.
    #[cold]
    fn shifted(&self) -> (Slot, Self) {
        let rest = Self {
            listed: self.listed.iter().skip(1).copied().collect(),
            rest: self.rest,
        };
        (self.at(0), rest)
    }

    /// Every value passed.
    fn values(&self) -> impl Iterator<Item = Slot> + '_ {
        self.listed.iter().copied().chain([self.rest])
    }
}

/// A call as the solve resolves it: the caller and its position, the callee's value or the
/// function the record names, and the receiver it binds (`None` for a construction's).
struct Call {
    caller: u32,
    at: (u32, u32),
    callee: Slot,
    known: Option<u32>,
    this: Option<Slot>,
    /// The bindings of one instance every path to the call stored (`AbstractFrame::stored`).
    stored: Vec<super::abstract_bindings::Binding>,
}

/// Realizes the call `site` the row of function `caller` reached on `frame`: what its callee
/// word names called with the call's receiver and arguments, the result the join of what they
/// return.
#[cold]
pub(super) fn realize(
    (stage, calls): (&mut Abstract, &mut Calls),
    program: &ResidualProgram,
    (caller, frame): (u32, &mut AbstractFrame),
    site: Invocation,
) {
    let call = Call {
        caller,
        at: frame.at,
        callee: callee_slot(stage, frame, &site),
        known: match site.callee {
            Callee::Known(function) => Some(u32::from(function)),
            _ => None,
        },
        this: (site.receiver != Receiver::Allocated)
            .then(|| receiver_slot(stage, frame, site.receiver)),
        stored: frame.stored.clone(),
    };
    let passed = passed(stage, calls, program, (caller, frame), &site);
    let result = invoke((stage, calls), program, call, passed);
    frame.write(stage, site.result, result.value, result.ty);
}

/// The call `call` on `passed`: a realm native's by its row's effect, else the closures its
/// callee names. Calling `null` or `undefined` raises: nothing is handed on or returned.
#[cold]
fn invoke(
    (stage, calls): (&mut Abstract, &mut Calls),
    program: &ResidualProgram,
    call: Call,
    passed: Passed,
) -> Slot {
    if call.known.is_none() && call.callee.ty.is_subtype(Type::NULLISH) {
        return Slot::UNSET;
    }
    if let Some(made) = stage.made(call.callee) {
        return realm_construction(stage, &call, (made, &passed));
    }
    match stage.natives(call.callee) {
        Some(natives) => native_call((stage, calls), program, call, (&natives, passed)),
        None => script_call((stage, calls), program, call, passed),
    }
}

/// Enters each of `callees` from `caller` with receiver `this` and the values `passed`: the join
/// of what they return.
#[cold]
fn enter(
    (stage, calls): (&mut Abstract, &mut Calls),
    program: &ResidualProgram,
    (caller, this, passed): (u32, Slot, &Passed),
    (callees, stored): (Vec<u32>, &[super::abstract_bindings::Binding]),
) -> Slot {
    let mut returned = Slot::UNSET;
    for callee in callees {
        stage.entered_again(callee);
        let mut entry = entered(stage, program, (this, passed), callee);
        entry.stored = stored.to_vec();
        calls.enter(stage, callee, entry);
        calls.pass_extras(stage, program, callee, passed);
        let callers = &mut calls.callers[callee as usize];
        if !callers.contains(&caller) {
            callers.push(caller);
        }
        returned = returned.join(stage, calls.returned[callee as usize]);
    }
    returned
}

/// A call or construction of a realm constructor that runs no guest code: a fresh record of the
/// call's site, linked to the constructor's prototype, holding the values passed as its
/// elements (`Array`); for `Object`, its object argument where it may be one; for `Date`, a
/// record holding its time value, a Number (called, a String).
#[cold]
fn realm_construction(stage: &mut Abstract, call: &Call, (made, passed): (Made, &Passed)) -> Slot {
    // `Date()` called answers a String of the time now, its arguments unread.
    if made == Made::Time && call.this.is_some() {
        return Slot::of_type(Type::language(crate::ValueType::String));
    }
    let record = stage.constructed(call.at, call.callee);
    match made {
        Made::Elements => {
            for value in passed.values() {
                stage.named_store(record, ELEMENTS, value);
            }
            record
        }
        Made::Wraps if !passed.at(0).ty.is_subtype(Type::IMMEDIATE) => {
            let joined = record.join(stage, passed.at(0));
            let objects = Type::language(crate::ValueType::Object)
                .join(Type::language(crate::ValueType::Function));
            Slot {
                ty: objects,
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
        Made::Wraps | Made::Opaque => record,
    }
}

/// A call of the closures `call` names: each entered, the result what they return (a
/// construction's, its receiver where they return no object); released where its callee names
/// anything else.
#[cold]
fn script_call(
    (stage, calls): (&mut Abstract, &mut Calls),
    program: &ResidualProgram,
    call: Call,
    passed: Passed,
) -> Slot {
    // A call of `null`, `undefined` or nothing at all raises before any callee runs: it hands nothing on.
    if call.known.is_none() && (call.callee == Slot::UNSET || call.callee.ty.is_subtype(Type::NULLISH)) {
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
    let this = match call.this {
        Some(this) => this,
        None => {
            let record = stage.constructed(call.at, call.callee);
            let mut atoms = calls.prefix[callees[0] as usize].clone();
            atoms.retain(|atom| callees.iter().all(|&callee| calls.prefix[callee as usize].contains(atom)));
            stage.definite_fields(record, &atoms);
            record
        }
    };
    let returned = enter(
        (stage, calls),
        program,
        (call.caller, this, &passed),
        (callees, &call.stored),
    );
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
    program: &ResidualProgram,
    call: Call,
    (natives, passed): (&[Native], Passed),
) -> Slot {
    let all = |rule: fn(Native) -> bool| natives.iter().all(|native| rule(*native));
    let Some(receiver) = call.this else {
        return released(stage, &call, &passed);
    };
    let forwarded = match (all(Native::forwards), all(Native::forwards_list)) {
        (true, _) => Some(passed.shifted()),
        (_, true) => Some((passed.at(0), listed(stage, passed.at(1)))),
        _ => None,
    };
    if let Some((this, passed)) = forwarded {
        let call = Call {
            callee: receiver,
            known: None,
            this: Some(this),
            ..call
        };
        return invoke((stage, calls), program, call, passed);
    }
    native_effect(stage, natives, receiver, &passed)
        .unwrap_or_else(|| released(stage, &call, &passed))
}

/// The arguments an `apply` passes from `list`: its elements, or none where it is `null` or
/// `undefined`.
#[cold]
fn listed(stage: &mut Abstract, list: Slot) -> Passed {
    let rest = match list.ty.is_subtype(Type::NULLISH) {
        true => super::abstract_objects::undefined(),
        false => stage.element_of(list),
    };
    Passed {
        listed: Vec::new(),
        rest,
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
    let number = Slot {
        ty: Type::NUMBER,
        ..Slot::ANY
    };
    if all(Native::is_math_function) {
        stage.release(
            passed
                .values()
                .filter(|slot| !slot.ty.is_subtype(Type::NUMBER)),
        );
        return Some(number);
    }
    if all(Native::adds_elements) {
        for argument in passed.listed.iter().copied() {
            stage.named_store(receiver, ELEMENTS, argument);
        }
        return Some(number);
    }
    if all(Native::joins_elements) {
        let elements = stage.element_of(receiver);
        stage.converted([elements, passed.at(0)]);
        return Some(Slot::of_type(Type::language(crate::ValueType::String)));
    }
    if all(Native::answers_time_value) && stage.time_value(receiver) {
        return Some(number);
    }
    // A native that takes an element out (`pop`, `shift`) shrinks its receiver.
    all(Native::takes_element).then(|| {
        stage.holed(receiver);
        stage.element_of(receiver)
    })
}

/// A call the solve cannot resolve: its callee, receiver and arguments are handed to code it does
/// not see (`Abstract::release`), and it returns any word.
#[cold]
fn released(stage: &mut Abstract, call: &Call, passed: &Passed) -> Slot {
    let handed: Vec<Slot> = [call.callee]
        .into_iter()
        .chain(call.this)
        .chain(passed.values())
        .collect();
    stage.release(handed);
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

/// The value a call's callee is: its register's, or the method its receiver's atom reads.
fn callee_slot(stage: &mut Abstract, frame: &AbstractFrame, site: &Invocation) -> Slot {
    match site.callee {
        Callee::Register(register) => frame.slot(register),
        Callee::Method { atom, .. } => {
            let receiver = receiver_slot(stage, frame, site.receiver);
            stage.named_load(receiver, atom)
        }
        Callee::Known(_) => Slot::ANY,
    }
}

/// The receiver a call binds as `this`: a register's value, the activation's `this` or the field
/// of it a path reads, `undefined`; any value otherwise.
fn receiver_slot(stage: &mut Abstract, frame: &AbstractFrame, receiver: Receiver) -> Slot {
    match receiver {
        Receiver::Register(register) => frame.slot(register),
        Receiver::This { path: None } => frame.this,
        Receiver::This {
            path: Some((atom, _)),
        } => stage.named_load(frame.this, atom),
        Receiver::Undefined => super::abstract_objects::undefined(),
        _ => Slot::ANY,
    }
}

/// The functions `value` may be: the function the record names, else the closures every site it
/// names makes; `None` where any site it may name makes no closure.
#[cold]
fn callees(stage: &Abstract, value: Slot, known: Option<u32>) -> Option<Vec<u32>> {
    if let Some(function) = known {
        return Some(vec![function]);
    }
    stage
        .sites(value.value)
        .iter()
        .map(|&site| match stage.allocation(site) {
            Allocation::Closure { function } => Some(function),
            _ => None,
        })
        .collect()
}

/// The values `site` passes: its registers' in order, then `undefined`; a forwarding call's
/// last is the caller's own arguments, any of the values its calls passed it.
#[cold]
fn passed(
    stage: &mut Abstract,
    calls: &Calls,
    program: &ResidualProgram,
    (caller, frame): (u32, &AbstractFrame),
    site: &Invocation,
) -> Passed {
    let mut registers = match site.arguments {
        Arguments::Window { first, count } => (0..count).map(|at| first + at).collect(),
        Arguments::List(list) => list.registers(&program.method_arguments).to_vec(),
    };
    let mut rest = super::abstract_objects::undefined();
    if site.forwards && registers.pop().is_some() {
        let params = usize::from(program.function(caller as usize).params);
        let entry = calls.entries[caller as usize].as_ref();
        for slot in entry
            .into_iter()
            .flat_map(|entry| entry.slots.iter().take(params))
        {
            rest = rest.join(stage, *slot);
        }
    }
    let listed = registers
        .into_iter()
        .map(|register: Register| frame.slot(register))
        .collect();
    Passed { listed, rest }
}

/// The frame `callee` is entered with: each parameter the value `passed` at its position, in its
/// home register or else its local slot, its `this` the call's receiver, and every other register
/// any word.
#[cold]
pub(super) fn entered(
    stage: &mut Abstract,
    program: &ResidualProgram,
    (this, passed): (Slot, &Passed),
    callee: u32,
) -> AbstractFrame {
    let function = program.function(callee as usize);
    let mut entry = AbstractFrame::new(usize::from(function.registers), this);
    entry.slots.fill(Slot::ANY);
    let homes = crate::bytecode::unfold::parameter_homes(function);
    for parameter in 0..function.params {
        let value = passed.at(usize::from(parameter));
        match homes.iter().find(|(at, _)| *at == parameter) {
            Some(&(_, home)) => {
                if let Some(slot) = entry.slots.get_mut(usize::from(home)) {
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
        program: &ResidualProgram,
        callee: u32,
        passed: &Passed,
    ) {
        let function = program.function(callee as usize);
        let mut extras = passed.rest;
        for slot in passed.listed.iter().skip(usize::from(function.params)) {
            extras = extras.join(stage, *slot);
        }
        if let Some(slot) = function.arguments_slot {
            stage.bind_arguments(
                (callee, slot),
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
