//! The result count is a separate channel from the primary return word.
//! Track it through tail calls so an applied argument array can disappear.
use super::super::abstract_host::HostObject;
use super::super::host_rows::{HostRow, trailing_window};
use super::super::{Arguments, Callee, Invocation, Receiver};
use super::*;
use crate::bytecode::Register;
use crate::compile::liveness::RegisterMasks;

impl Solved {
    /// The fact common to all reachable normal continuations of a row.
    /// A fused return reads the post-write frame inside the same instruction.
    pub fn normal_result(&self, pc: usize, instruction: WideInstruction, register: Register) -> Option<Slot> {
        let index = usize::from(register);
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
    Text(u32),
    Nil,
}

impl Extra {
    fn of(stage: &Abstract, slot: Slot) -> Option<Self> {
        use crate::{ValueType, typed_ir::Type};
        if slot.ty == Type::UNDEFINED {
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

    fn constant(self) -> (Effect, crate::staged::Constant) {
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
            (Self::Zero | Self::One | Self::Dynamic | Self::Multiple(_), Self::Zero | Self::One | Self::Dynamic | Self::Multiple(_)) => {
                Self::Dynamic
            }
        }
    }
}

impl Flow<'_> {
    /// Resolve calls against the program and retain effects only with their input frames.
    pub(super) fn realize_effect(&mut self, pc: usize, frame: &mut AbstractFrame) {
        let original = frame.effect.take();
        let call = self.arguments(pc, frame, original);
        let effect = match (call, self.program.as_mut()) {
            (Some(Effect::Call(site, array)), Some((program, caller, calls))) => Some(realize(
                (self.stage.get_mut(), calls),
                (program, self.context),
                (*caller, frame),
                (site, array),
            )),
            // An open world's callee is the rest of the program's: it returns any word.
            (Some(Effect::Call(site, _)), None) => {
                frame.write(
                    self.stage.get_mut(),
                    site.result,
                    AbstractValue::TOP,
                    crate::typed_ir::Type::ANY,
                );
                None
            }
            (effect, _) => effect,
        };
        let effect = self.observed(pc, frame, effect);
        if let Some(Some(before)) = self.before.get_mut(pc) {
            before.effect = effect;
        }
    }

    /// A declaration overwrites the dead-zone marker before any observer
    /// if its initializer only moves registers or loads constants. Keep the
    /// initializing store itself, including its captured cell and all uses.
    fn overwritten_open(&self, source: u32, pc: usize, opened: u16) -> bool {
        let Some((program, ..)) = self.program.as_ref() else { return false };
        if !program.function(source as usize).handlers.is_empty() || self.code[pc].returns_from_frame() {
            return false;
        }
        for (at, &row) in self.code.iter().enumerate().skip(pc + 1) {
            if self.blocks.leaders.contains(at) || row.returns_from_frame() {
                return false;
            }
            match Operation::<(), ()>::decode(row, self.context) {
                Some(Operation::Move { .. } | Operation::LoadConst { .. }) => {}
                Some(Operation::StoreEnvLocal { slot, initialize: true, .. }) => return slot == opened,
                Some(Operation::LoadLocalPlain { .. }) |
                Some(Operation::StoreLocalPlain { .. }) |
                Some(Operation::LoadLocalChecked { .. }) |
                Some(Operation::StoreLocalChecked { .. }) |
                Some(Operation::InitializeLocal { .. }) |
                Some(Operation::Jump { .. }) |
                Some(Operation::JumpIf { .. }) |
                Some(Operation::LoadThis { .. }) |
                Some(Operation::LoadCallee { .. }) |
                Some(Operation::Number { .. }) |
                Some(Operation::RequireObjectCoercible { .. }) |
                Some(Operation::RequireIteratorResult { .. }) |
                Some(Operation::LogicalNot { .. }) |
                Some(Operation::TypeofIndex { .. }) |
                Some(Operation::TypeofTest { .. }) |
                Some(Operation::TypeofString { .. }) |
                Some(Operation::IndexWrite { .. }) |
                Some(Operation::AddSite { .. }) |
                Some(Operation::NamingSite { .. }) |
                Some(Operation::InstanceOf { .. }) |
                Some(Operation::DirectArray { .. }) |
                Some(Operation::ArrayLength { .. }) |
                Some(Operation::TypedLength { .. }) |
                Some(Operation::ArrayAppend { .. }) |
                Some(Operation::Allocate { .. }) |
                Some(Operation::SuperConstArrayObject2 { .. }) |
                Some(Operation::DefineElement { .. }) |
                Some(Operation::Safepoint { .. }) |
                Some(Operation::GuardIdentity { .. }) |
                Some(Operation::GuardRealm { .. }) |
                Some(Operation::GuardDeclared { .. }) |
                Some(Operation::GuardPrototype { .. }) |
                Some(Operation::GuardShape { .. }) |
                Some(Operation::GuardStores { .. }) |
                Some(Operation::BackEdge { .. }) |
                Some(Operation::IndexSetHelper { .. }) |
                Some(Operation::LoadName { .. }) |
                Some(Operation::Void { .. }) |
                Some(Operation::Unary { .. }) |
                Some(Operation::PropertyKey { .. }) |
                Some(Operation::Equality { .. }) |
                Some(Operation::Binary { .. }) |
                Some(Operation::LoadEnvLocal { .. }) |
                Some(Operation::StoreEnvLocal { .. }) |
                Some(Operation::ArgumentsLength { .. }) |
                Some(Operation::ArgumentGet { .. }) |
                Some(Operation::CloneEnv { .. }) |
                Some(Operation::GlobalTypeof { .. }) |
                Some(Operation::SetFunctionName { .. }) |
                Some(Operation::GlobalWrite { .. }) |
                Some(Operation::GlobalLexicalLoad { .. }) |
                Some(Operation::GlobalLexicalStore { .. }) |
                Some(Operation::Protocol { .. }) |
                Some(Operation::ForInNext { .. }) |
                Some(Operation::EnumeratedGet { .. }) |
                Some(Operation::FieldStoreMiss { .. }) |
                Some(Operation::IteratorCleanupPush { .. }) |
                Some(Operation::IteratorCleanupPop { .. }) |
                Some(Operation::StringCaseIndex { .. }) |
                Some(Operation::Suspend { .. }) |
                Some(Operation::Nop { .. }) |
                Some(Operation::GetField { .. }) |
                Some(Operation::SetField { .. }) |
                Some(Operation::StoreField { .. }) |
                Some(Operation::FieldGetHost { .. }) |
                Some(Operation::FieldAdd { .. }) |
                Some(Operation::Delete { .. }) |
                Some(Operation::IndexGetHost { .. }) |
                Some(Operation::Call { .. }) |
                Some(Operation::SpreadCall { .. }) |
                Some(Operation::SuperCall { .. }) |
                Some(Operation::Return { .. }) |
                Some(Operation::Throw { .. }) |
                Some(Operation::ElementRead { .. }) |
                Some(Operation::ElementReadOperand { .. }) |
                Some(Operation::IncDecLocal { .. }) |
                Some(Operation::ElementWrite { .. }) |
                Some(Operation::LoadCapture { .. }) |
                Some(Operation::StoreCapture { .. }) |
                Some(Operation::CompareJump { .. }) |
                Some(Operation::WasmFloat { .. }) |
                Some(Operation::WasmInt { .. }) |
                Some(Operation::WasmJump { .. }) |
                Some(Operation::BranchTable { .. }) |
                Some(Operation::WasmState { .. }) |
                Some(Operation::WasmAccess { .. }) |
                Some(Operation::WasmVector { .. }) |
                Some(Operation::Prologue { .. }) |
                Some(Operation::BodyEntry { .. }) => return false,
            }
        }
        false
    }

    fn observed(&mut self, pc: usize, frame: &mut AbstractFrame, effect: Option<Effect>) -> Option<Effect> {
        if let Some(Effect::Open(slot)) = effect
            && self.overwritten_open(frame.at.0, pc, slot)
        {
            return Some(Effect::Virtual);
        }
        // Under nullish-or-false truth every number is present. Both
        // successors must discard the original numeric payload.
        let Some(Effect::Recognize { callee, .. }) = effect else { return effect };
        let result = self.code[pc].result_register();
        if !self.presence_only(frame.at.0, pc, result) {
            return Some(Effect::Callee(callee));
        }
        let ty = crate::typed_ir::Type::language(crate::ValueType::Boolean);
        frame.write(self.stage.get_mut(), result, AbstractValue::TOP, ty);
        effect
    }

    fn presence_only(&mut self, source: u32, pc: usize, result: Register) -> bool {
        let branch = pc + 1;
        if self.code[pc].returns_from_frame() || self.blocks.leaders.contains(branch) {
            return false;
        }
        let Some(&next) = self.code.get(branch) else { return false };
        let Some(Operation::JumpIf { register, truth: crate::staged::TruthRule::NullishOrFalse, .. }) =
            Operation::<(), ()>::decode(next, self.context)
        else { return false };
        let edges = crate::bytecode::instruction_successors(branch, next);
        let &[fallthrough, taken] = edges.as_slice() else { return false };
        result == register
            && self.dead_after(source, fallthrough, result)
            && self.dead_after(source, taken, result)
    }

    /// A projected call names its body. A whole-function solve retains
    /// the callee value and can use the same summary for a unique closure.
    pub(super) fn resume(&self, pc: usize, frame: &mut AbstractFrame) -> bool {
        let Some((program, _, calls)) = self.program.as_ref() else {
            return true;
        };
        if matches!(self.effect_at(pc), Some(Effect::Abrupt)) {
            return false;
        }
        let Some(body) = self.callee_body(pc) else { return true };
        let function = program.function(calls.source(body) as usize);
        function.is_async || function.is_generator || calls.resume(body, frame)
    }

    /// The effect the row at `pc` proved. Only a program's solve records effects (`before`).
    fn effect_at(&self, pc: usize) -> Option<Effect> {
        self.before.get(pc)?.as_ref()?.effect
    }

    /// The body the call at `pc` enters: its `Direct` body, or the one closure its `Callee` names.
    fn callee_body(&self, pc: usize) -> Option<u32> {
        match self.effect_at(pc)? {
            Effect::Direct(body) => Some(body),
            Effect::Callee(slot) => super::super::abstract_program::closure(&self.stage.borrow(), slot),
            Effect::Abrupt { .. } |
            Effect::TimeRecord { .. } |
            Effect::TimeValue { .. } |
            Effect::Clock { .. } |
            Effect::Constant { .. } |
            Effect::Math { .. } |
            Effect::Choice { .. } |
            Effect::Recognize { .. } |
            Effect::Alias { .. } |
            Effect::ReturnWindow { .. } |
            Effect::Virtual { .. } |
            Effect::Pack { .. } |
            Effect::Branch { .. } |
            Effect::Literal { .. } |
            Effect::Input { .. } |
            Effect::TextNumber { .. } |
            Effect::Concatenate { .. } |
            Effect::Call { .. } |
            Effect::EmptyRecord { .. } |
            Effect::Line { .. } |
            Effect::Open { .. } |
            Effect::Environment { .. } |
            Effect::Field { .. } => None,
        }
    }

    /// Joins what the callee of the call at `pc` throws out of this function (`Calls::abrupt`).
    /// A call the solve does not resolve to one body (a native, a polymorphic or unknown callee, an open world's
    /// callee) may throw any word; a proven line writes none.
    pub(super) fn escape_callee(&mut self, block: usize, pc: usize, call: bool) {
        if !call || matches!(self.effect_at(pc), Some(Effect::Line)) {
            return;
        }
        let thrown = match (self.program.as_ref(), self.callee_body(pc)) {
            (Some((_, _, calls)), Some(body)) => calls.abrupt[body as usize],
            _ => Slot::ANY,
        };
        self.escape(block, thrown);
    }

    /// Joins what the row of `control` throws out of this function: the value a throw raises, or any word where the
    /// row always raises (`Effect::Abrupt`).
    pub(super) fn escapes(&mut self, block: usize, frame: &AbstractFrame, control: Option<AbstractControl>) {
        if let Some(AbstractControl::Raise(register)) = control {
            self.escape(block, frame.slot(register));
        }
        if matches!(frame.effect, Some(Effect::Abrupt)) {
            self.escape(block, Slot::ANY);
        }
    }

    /// Joins `thrown` into what this function throws out of itself, unless a handler of `block` catches it.
    fn escape(&mut self, block: usize, thrown: Slot) {
        let caught = self.blocks.targets[block]
            .iter()
            .zip(&self.blocks.kinds[block])
            .any(|(_, kind)| *kind == ControlEdge::Handler);
        if !caught {
            self.thrown = self.thrown.join(self.stage.get_mut(), thrown);
        }
    }

    #[cold]
    pub(super) fn record_return(&mut self, frame: &AbstractFrame, register: Register) {
        let pc = frame.at.1 as usize;
        if self.code[pc].split_return().1
            && let Some(Some(before)) = self.before.get_mut(pc)
        {
            before.returned = Some(Box::new(Snapshot::from(frame)));
        }
        let slot = frame
            .slots
            .get(usize::from(register))
            .copied()
            .unwrap_or(Slot::ANY);
        self.returned = self.returned.join(self.stage.get_mut(), slot);
        self.count = self.count.join(self.result_count(pc));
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
            Some(Effect::ReturnWindow { second, .. }) => {
                let slot = row.slots[usize::from(second)];
                Count::Multiple(Extra::of(&self.stage.borrow(), slot))
            }
            // Each of these rewrites supplies exactly one result, even
            // when its word is held entirely by the specialization.
            Some(
                Effect::Virtual
                | Effect::Alias(_)
                | Effect::Constant(_)
                | Effect::Choice(_)
                | Effect::Recognize { .. }
                | Effect::Literal(_),
            ) => Count::One,
            Some(Effect::Callee(slot)) if slot == Slot::UNSET => Count::Pending,
            None |
            Some(Effect::Abrupt { .. }) |
            Some(Effect::TimeRecord { .. }) |
            Some(Effect::TimeValue { .. }) |
            Some(Effect::Clock { .. }) |
            Some(Effect::Math { .. }) |
            Some(Effect::ReturnWindow { .. }) |
            Some(Effect::Pack { .. }) |
            Some(Effect::Branch { .. }) |
            Some(Effect::Input { .. }) |
            Some(Effect::TextNumber { .. }) |
            Some(Effect::Concatenate { .. }) |
            Some(Effect::Call { .. }) |
            Some(Effect::EmptyRecord { .. }) |
            Some(Effect::Callee { .. }) |
            Some(Effect::Direct { .. }) |
            Some(Effect::Line { .. }) |
            Some(Effect::Open { .. }) |
            Some(Effect::Environment { .. }) |
            Some(Effect::Field { .. }) => Count::Dynamic,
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
            match self.before[pc - 1].as_ref().and_then(|row| row.effect) {
                Some(Effect::Pack(Some(arguments))) => {
                    self.before[pc].as_mut()?.arguments = Some(arguments);
                    site.arguments = arguments;
                    return Some(Effect::Call(site, None));
                }
                Some(Effect::Pack(None)) => Effect::Callee(Slot::UNSET),
                None |
                Some(Effect::Abrupt { .. }) |
                Some(Effect::TimeRecord { .. }) |
                Some(Effect::TimeValue { .. }) |
                Some(Effect::Clock { .. }) |
                Some(Effect::Constant { .. }) |
                Some(Effect::Math { .. }) |
                Some(Effect::Choice { .. }) |
                Some(Effect::Recognize { .. }) |
                Some(Effect::Alias { .. }) |
                Some(Effect::ReturnWindow { .. }) |
                Some(Effect::Virtual { .. }) |
                Some(Effect::Branch { .. }) |
                Some(Effect::Literal { .. }) |
                Some(Effect::Input { .. }) |
                Some(Effect::TextNumber { .. }) |
                Some(Effect::Concatenate { .. }) |
                Some(Effect::Call { .. }) |
                Some(Effect::EmptyRecord { .. }) |
                Some(Effect::Callee { .. }) |
                Some(Effect::Direct { .. }) |
                Some(Effect::Line { .. }) |
                Some(Effect::Open { .. }) |
                Some(Effect::Environment { .. }) |
                Some(Effect::Field { .. }) => return original,
            }
        } else if let Some(effect) = self.take_first(pc, frame, site) {
            return Some(effect);
        } else if let Some(pack) = self.pack(pc, frame, site) {
            pack
        } else {
            return original;
        };
        let empty = Slot::UNSET;
        frame.write(self.stage.get_mut(), site.result, empty.value, empty.ty);
        Some(effect)
    }

    /// Only an adjacent producer in this block owns the extra channel.
    /// Different returns must agree before its consumer can disappear.
    fn take_first(
        &mut self,
        pc: usize,
        frame: &mut AbstractFrame,
        site: Invocation,
    ) -> Option<Effect> {
        if site.forwards || site.receiver == Receiver::Allocated || site.arguments.count() != 0 {
            return None;
        }
        let Callee::Register(reg) = site.callee else {
            return None;
        };
        let host = self.stage.get_mut().host_value(frame.slot(reg))?;
        let HostObject::Operation(_, HostRow::TakeFirstExtraReturn) = host else {
            return None;
        };
        let second = match self.call_count(pc - 1) {
            Count::Zero | Count::One => Extra::Nil,
            Count::Multiple(Some(value)) => value,
            Count::Pending | Count::Multiple { .. } | Count::Dynamic => return None,
        };
        let (effect, constant) = second.constant();
        let (value, ty) = super::super::abstract_frame::constant_word(constant);
        frame.write(self.stage.get_mut(), site.result, value, ty);
        Some(effect)
    }

    /// A scalar tail is already in the last register. Zero results remove
    /// that register, even though its primary word would also represent nil.
    fn pack(&mut self, pc: usize, frame: &AbstractFrame, site: Invocation) -> Option<Effect> {
        let Callee::Register(callee) = site.callee else {
            return None;
        };
        let host = self.stage.get_mut().host_value(frame.slot(callee))?;
        if !matches!(host, HostObject::Operation(_, HostRow::PackTrailingReturns)) {
            return None;
        }
        let Arguments::Window { first, count } = site.arguments else {
            return None;
        };
        let last = first.checked_add(count.checked_sub(1)?)?;
        if site.forwards
            || site.receiver == Receiver::Allocated
            || (first..=last).contains(&site.result)
        {
            return None;
        }
        if !self.transient(pc, frame.at.0, site.result)
            || self.code[pc - 1].defined_register() != Some(last)
        {
            return None;
        }
        let returns = match self.call_count(pc - 1) {
            Count::Zero => 0,
            Count::One => 1,
            Count::Pending => return Some(Effect::Pack(None)),
            Count::Multiple(_) | Count::Dynamic => return None,
        };
        let count = u16::try_from(trailing_window(usize::from(count), returns)?).ok()?;
        Some(Effect::Pack(Some(Arguments::Window { first, count })))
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
        let (plain, returning) = next.split_return();
        let Some((site, array)) = Operation::<(), ()>::decode(plain, self.context)
            .and_then(|op| op.gathered_call())
            .and_then(|(call, result)| call.applied(result))
        else {
            return false;
        };
        if array != temp
            || site.callee == Callee::Register(temp)
            || site.receiver == Receiver::Register(temp)
        {
            return false;
        }
        if returning || site.result == temp {
            return true;
        }
        self.dead_after(source, consumer + 1, temp)
    }

    /// A frontend need not have retained GC masks. Use the same liveness
    /// solve lazily and keep its answer for the remaining calls of this body.
    #[cold]
    fn dead_after(&mut self, source: u32, pc: usize, temp: Register) -> bool {
        let Some((program, _, _)) = self.program.as_ref() else {
            return false;
        };
        if let Some(masks) = program.register_root_masks(source) {
            return !masks.is_live(pc, temp);
        }
        self.masks
            .get_or_init(|| {
                RegisterMasks::of(
                    program.function(source as usize),
                    *program,
                    &program.field_sites,
                    &program.superinstructions,
                )
            })
            .as_ref()
            .is_some_and(|m| !m.is_live(pc, temp))
    }
}
