//! The result count is a separate channel from the primary return word.
//! Track it through tail calls so an applied argument array can disappear.
mod rows;
use super::super::abstract_host::HostObject;
use super::super::host_rows::{HostRow, trailing_window};
use super::super::{Arguments, Callee, Invocation, Receiver};
use super::*;
use rows::plain_effects;
mod observers;
mod trailing;
mod extras;
use super::super::register_frame::Frame;
use crate::ResidualProgram;
use crate::bytecode::Register;
use crate::compile::liveness::RegisterMasks;
use crate::staged::abstract_frame::NormalResults;
use quench_facts::ids::TextId;

impl Invocation {
    /// The only consumer that reads just the first extra result.
    pub(in crate::staged) fn first_extra(
        self, stage: &Abstract, read: impl FnOnce(Register) -> Slot,
    ) -> Option<Register> {
        if self.forwards || self.receiver == Receiver::Allocated || self.arguments.count() != 0 {
            return None;
        }
        let Callee::Register(reg) = self.callee else {
            return None;
        };
        let host = stage.host_value(read(reg))?;
        let HostObject::Operation(_, HostRow::TakeFirstExtraReturn) = host else {
            return None;
        };
        Some(self.result)
    }
}

impl Solved {
    /// The fact common to all reachable normal continuations of a row.
    /// A fused return reads the post-write frame inside the same instruction.
    pub fn normal_result(
        &self,
        pc: usize,
        instruction: WideInstruction,
        register: Register,
    ) -> Option<Slot> {
        let index = register.index();
        if let Some(after) = self.before.get(pc)?.as_ref()?.returned.as_deref() {
            return Some(after.slots[index]);
        }
        let mut result = None;
        let mut agrees = true;
        crate::bytecode::for_each_instruction_successor(pc, instruction, |next| {
            if let Some(Some(after)) = self.before.get(next) {
                let slot = after.slots[index];
                agrees &= *result.get_or_insert(slot) == slot;
            }
        });
        result.filter(|_| agrees)
    }
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub enum Count {
    #[default]
    Pending,
    Zero,
    One,
    /// Two or more values. The first extra can be static even though
    /// the complete window cannot be packed into the primary register.
    Multiple(Option<Extra>),
    Dynamic,
}

/// A first extra result the ordinary constant row can reconstruct.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Extra {
    Integer(i32),
    Boolean(bool),
    Text(TextId),
    Nil,
}

impl Extra {
    fn of(stage: &Abstract, slot: Slot) -> Option<Self> {
        use crate::{ValueType, typed_ir::Type};
        if slot.ty == Type::language(ValueType::Undefined) {
            return Some(Self::Nil);
        }
        if slot.ty == Type::language(ValueType::Boolean) {
            return slot.presence().known().map(Self::Boolean);
        }
        if slot.ty == Type::language(ValueType::String) {
            let &[index] = stage.string_indices(&slot.value)? else {
                return None;
            };
            return Some(Self::Text(index));
        }
        let range = slot.ty.int_range()?;
        (range.min == range.max).then_some(Self::Integer(i32::try_from(range.min).ok()?))
    }

    pub(in crate::staged) fn constant(self) -> (Effect, crate::staged::Constant) {
        use crate::{Value, staged::Constant};
        let value = match self {
            Self::Integer(i) => Value::integer(i),
            Self::Boolean(b) => Value::boolean(b),
            Self::Nil => Value::UNDEFINED,
            Self::Text(index) => return (Effect::Literal(index), Constant::text(index)),
        };
        (Effect::Constant(value), Constant::untyped(value))
    }
}

impl Count {
    pub(in crate::staged) fn join(self, other: Self) -> Self {
        match (self, other) {
            (Self::Pending, value) | (value, Self::Pending) => value,
            (a, b) if a == b => a,
            (Self::Multiple(_), Self::Multiple(_)) => Self::Multiple(None),
            (
                Self::Zero | Self::One | Self::Dynamic | Self::Multiple(_),
                Self::Zero | Self::One | Self::Dynamic | Self::Multiple(_),
            ) => Self::Dynamic,
        }
    }
}

impl Flow<'_> {
    /// Resolve calls against the program and retain effects only with their input frames.
    fn origins(&mut self, pc: usize, call: Option<Effect>) -> Option<super::super::abstract_bindings::CallOrigins> {
        if self.open.is_some() { return None }
        let Effect::Call(site, None) = call? else { return None };
        super::super::abstract_program::Origin::bind(
            self.stage.get_mut(), self.code, &self.before, &self.blocks.leaders, pc, site)
            .map(|origin| origin.fact())
            .or_else(|| self.counted_receiver(pc, site))
            .map(|fact| smallvec::smallvec![fact])
            .or_else(|| super::super::abstract_program::Origin::argument_fields(
                self.program.as_ref()?.2, self.stage.get_mut(), self.code, &self.before, &self.blocks.leaders, pc, site, self.context))
    }

    pub(super) fn realize_effect(&mut self, pc: usize, frame: &mut AbstractFrame) {
        let original = frame.effect.take();
        let call = self.arguments(pc, frame, original);
        let origins = self.origins(pc, call).unwrap_or_default();
        let effect = match (call, self.program.as_mut()) {
            (Some(Effect::Call(site, array)), Some((set, caller, calls))) => Some(realize(
                (self.stage.get_mut(), calls),
                set,
                (*caller, frame),
                (site, array), &origins,
            )),
            // An open world's callee may retain every input before writing.
            (Some(Effect::Call(..) | Effect::SuperCall(_)), None) => {
                super::rows::unknown(self.stage.get_mut(), frame, self.code[pc].split_return().0);
                None
            }
            (Some(Effect::SuperCall(site)), Some((set, caller, calls))) => Some(realize_super(
                (self.stage.get_mut(), calls),
                set,
                (*caller, frame),
                site,
            )),
            (effect, _) => effect,
        };
        if self.open.is_none() && let Some(Effect::Call(site, None)) = call
            && let Some(Effect::Direct(target)) = effect
            && let Some((_, _, calls)) = self.program.as_ref()
            && let start = self.blocks.ranges[self.blocks.block_of[pc]].start.max(self.entry.at.1 as usize)
            && let Some((value, effect)) = calls.indexed_result(self.stage.get_mut(), target, self.context,
                &self.code[start..=pc], &self.before[start..=pc], site)
        {
            frame.write(&mut **self.stage.get_mut(), site.result, value.value, value.ty);
            self.before[pc].as_mut().unwrap().effect = Some(effect);
            return;
        }
        let effect = self.observed(pc, frame, effect);
        if let Some(Some(before)) = self.before.get_mut(pc) {
            before.effect = effect;
        }
    }

    /// A projected call names its body. A whole-function solve retains
    /// the callee value and can use the same summary for a unique closure.
    pub(super) fn resume(&self, pc: usize, frame: &mut AbstractFrame) -> bool {
        let Some((set, _, calls)) = self.program.as_ref() else {
            return true;
        };
        if matches!(self.effect_at(pc), Some(Effect::PendingCall | Effect::Abrupt(_))) {
            return false;
        }
        let Some(body) = self.callee_body(pc) else {
            return true;
        };
        let function = set.record(calls.source(body));
        function.kind.is_async() || function.kind.is_generator() || calls.resume(body, frame)
    }

    /// The effect the row at `pc` proved. Only a program's solve records effects (`before`).
    pub(super) fn effect_at(&self, pc: usize) -> Option<Effect> {
        self.before.get(pc)?.as_ref()?.effect
    }

    /// The body the call at `pc` enters: its `Direct` body, or the one closure its `Callee` names.
    pub(super) fn callee_body(&self, pc: usize) -> Option<u32> {
        match self.effect_at(pc)? {
            Effect::Direct(body) => Some(body),
            Effect::Callee(slot) => {
                super::super::abstract_program::closure(&self.stage.borrow(), slot)
            }
            _ => None,
        }
    }

    #[cold]
    pub(super) fn record_return(&mut self, frame: &AbstractFrame, register: Register) {
        let pc = frame.at.1 as usize;
        let (producer, fused) = self.code[pc].split_return();
        if fused && let Some(Some(before)) = self.before.get_mut(pc) {
            before.output_only = self.program.as_ref().and_then(|(set, body, calls)| {
                use crate::compile::liveness::{RegisterSet, transfer};
                let (program, function) = set.function(calls.source(*body));
                if u32::from(program.function(function as usize).registers) > RegisterSet::BITS || before.arguments.is_some() {
                    return None;
                }
                let (reads, writes) = transfer(producer, program, &program.field_sites, &program.superinstructions);
                (writes.contains(register.index()) && !reads.contains(register.index())).then_some(register)
            });
            before.returned = Some(Box::new(Snapshot::from(frame)));
        }
        let slot = frame
            .slots
            .get(register.index())
            .copied()
            .unwrap_or(Slot::ANY);
        self.returned = self.returned.join(self.stage.get_mut(), slot);
        self.count = self.count.join(self.result_count(pc));
        let extra = self.result_extra(pc);
        self.extra_result = self.extra_result.join(self.stage.get_mut(), extra);
        if let Some((_, body, calls)) = self.program.as_mut() {
            calls.normal_exit(*body, frame);
        }
    }

    /// A plain return settles the channel. A tail call passes it on.
    fn result_count(&self, pc: usize) -> Count {
        let instruction = self.code[pc];
        if instruction.returns_no_values() {
            return Count::Zero;
        }
        if !instruction.returns_from_frame() || !super::super::makes_call(instruction.op()) {
            return Count::One;
        }
        self.call_count(pc)
    }

    fn call_count(&self, pc: usize) -> Count {
        if !super::super::makes_call(self.code[pc].op()) {
            return Count::Dynamic;
        }
        let Some((_, _, calls)) = self.program.as_ref() else {
            return Count::Dynamic;
        };
        let Some(row) = &self.before[pc] else {
            return Count::Dynamic;
        };
        match row.effect {
            Some(Effect::Direct(body)) => calls.counts[body as usize],
            // A `super(...)` answers its `this` once, whatever the parent returns.
            Some(Effect::Super(_) | Effect::SuperError(_)) => Count::One,
            Some(Effect::PendingCall) => Count::Pending,
            effect => match effect.and_then(Effect::normal_results) {
                Some(NormalResults::One) => Count::One,
                Some(NormalResults::Window(second)) => {
                    let slot = second.read(&row.slots);
                    Count::Multiple(Extra::of(&self.stage.borrow(), slot))
                }
                _ => Count::Dynamic,
            },
        }
    }

    /// The temporary and its sole consumer must be adjacent in one block.
    /// A pending producer contributes no argument values until its summary grows.
    fn arguments(
        &mut self,
        pc: usize,
        frame: &mut AbstractFrame,
        original: Option<Effect>,
    ) -> Option<Effect> {
        let Some(Effect::Call(mut site, array)) = original else {
            return original;
        };
        if self.program.is_none() || pc == 0 || self.blocks.leaders.contains(pc) {
            return original;
        }
        let effect = if array.is_some() {
            match self.packed(pc, &mut site, original) {
                Ok(effect) => effect,
                Err(result) => return result,
            }
        } else if let Some(effect) = self.take_first(pc, frame, site) {
            return Some(effect);
        } else {
            return self.trailing(pc, frame, site).or(original);
        };
        let empty = Slot::UNSET;
        frame.write(
            &mut **self.stage.get_mut(),
            site.result,
            empty.value,
            empty.ty,
        );
        Some(effect)
    }

    /// The applied argument array of the call at `site` (`pc`), as its producer at `pc - 1` packs it: the pack
    /// is the call's arguments, recorded at `pc`, and the call is returned with it (`Err`). A producer that packs
    /// none leaves an undefined array (`Ok`). Any other producer leaves the call as `original`.
    fn packed(
        &mut self,
        pc: usize,
        site: &mut Invocation,
        original: Option<Effect>,
    ) -> Result<Effect, Option<Effect>> {
        match self.before[pc - 1].as_ref().and_then(|row| row.effect) {
            Some(Effect::Pack(Some(arguments))) => {
                let Some(row) = self.before[pc].as_mut() else {
                    return Err(None);
                };
                row.arguments = Some(arguments);
                site.arguments = arguments;
                Err(Some(Effect::Call(*site, None)))
            }
            Some(Effect::Pack(None)) => Ok(Effect::PendingCall),
            None
            | Some(
                Effect::Direct { .. }
                | Effect::PendingCall | Effect::Callee { .. }
                | Effect::ReturnWindow { .. }
                | Effect::Assert { .. }
                | Effect::Virtual
                | Effect::Alias { .. }
                | Effect::Constant { .. }
                | Effect::Choice { .. }
                | Effect::Recognize { .. }
                | Effect::ParseNumber { .. } | Effect::NumberOr { .. } | Effect::Sum(_) | Effect::Align(_) | Effect::Trips(_)
                | Effect::Predicate(_) | Effect::TableIdentity | Effect::TakeFirst(_)
                | Effect::Literal { .. }
                | plain_effects!(),
            ) => Err(original),
        }
    }

    /// Only an adjacent producer in this block owns the extra channel.
    /// A pending producer yields bottom, so this row is solved again once its count settles.
    fn take_first(
        &mut self,
        pc: usize,
        frame: &mut AbstractFrame,
        site: Invocation,
    ) -> Option<Effect> {
        site.first_extra(self.stage.get_mut(), |reg| frame.slot(reg))?;
        let effect = match self.call_count(pc - 1) {
            Count::Pending => {
                self.write_first(frame, site.result, Slot::UNSET);
                Effect::PendingCall
            }
            Count::Zero | Count::One => self.first_constant(frame, site.result, Extra::Nil),
            Count::Multiple(Some(value)) => self.first_constant(frame, site.result, value),
            Count::Multiple(None) => {
                let slot = self.call_extra(pc - 1);
                self.write_first(frame, site.result, slot);
                Effect::TakeFirst(site.result)
            }
            Count::Dynamic => {
                self.write_first(frame, site.result, Slot::ANY);
                Effect::TakeFirst(site.result)
            }
        };
        Some(effect)
    }

    /// The pack cannot escape into a callee, receiver, handler or later read.
    #[cold]
    fn transient(&mut self, pc: usize, source: u32, temp: Register) -> bool {
        let consumer = pc + 1;
        let Some(next) = self.code.get(consumer) else {
            return false;
        };
        if self.blocks.leaders.contains(consumer) {
            return false;
        }
        let Some(site) = crate::staged::GatheredCall::applied_from(*next, temp) else {
            return false;
        };
        if site.returns || site.result == temp {
            return true;
        }
        self.dead_after(source, consumer + 1, temp)
    }

    /// A frontend need not have retained GC masks. Use the same liveness
    /// solve lazily and keep its answer for the remaining calls of this body.
    #[cold]
    fn dead_after(&mut self, source: u32, pc: usize, temp: Register) -> bool {
        let Some((set, _, _)) = self.program.as_ref() else {
            return false;
        };
        let (program, local) = set.function(source);
        if let Some(masks) = program.register_root_masks(local) {
            return !masks.is_live(pc, temp);
        }
        self.masks
            .get_or_init(|| {
                RegisterMasks::of(
                    set.record(source),
                    program,
                    &program.field_sites,
                    &program.superinstructions,
                )
            })
            .as_ref()
            .is_some_and(|m| !m.is_live(pc, temp))
    }
}

#[cfg(test)]
mod count_tests;

impl Body<'_> {
    pub(in crate::staged) fn dead_at(
        &self,
        program: &ResidualProgram,
        source: u32,
        pc: usize,
        temp: Register,
    ) -> bool {
        if let Some(masks) = program.register_root_masks(source) {
            return !masks.is_live(pc, temp);
        }
        self.masks
            .get_or_init(|| {
                RegisterMasks::of(
                    program.function(source as usize),
                    program,
                    &program.field_sites,
                    &program.superinstructions,
                )
            })
            .as_ref()
            .is_some_and(|m| !m.is_live(pc, temp))
    }
}
