//! The abstract frame's host steps: the callouts a row leaves to the host, answered by the bindings the solve
//! tracks (`HostStepFrame` over `AbstractFrame`): an activation's call, a global name, a protocol step, a
//! property key, a local step.

use crate::typed_ir::Lattice;
use super::*;
use crate::staged::abstract_stage::AbstractValue;
use crate::staged::abstract_word::AbstractCond;

impl<T: AbstractHalf<Word = AbstractValue, Cond = AbstractCond, Miss = ()>> HostStepFrame<T> for AbstractFrame {
    fn call_array(
        &mut self,
        _stage: &mut T,
        site: &super::super::Invocation,
        array: Register,
    ) -> Option<AbstractValue> {
        self.effect = Some(Effect::Call(*site, Some(array)));
        Some(AbstractValue::TOP)
    }

    /// A name step on the binding it names; a `typeof` is a string of the binding's value.
    fn global_name(
        &mut self,
        stage: &mut T,
        name: GlobalName,
        source: Option<Register>,
    ) -> Option<(AbstractValue, Type)> {
        let stage = stage.abstract_half();
        let (binding, store) = match name {
            GlobalName::Argument(index) => {
                self.effect = Some(Effect::Input(crate::staged::abstract_host::Input::FixedArgument(index)));
                return Some((AbstractValue::TOP, Type::ANY));
            }
            GlobalName::Load { atom, .. } => (Binding::Name(atom), false),
            GlobalName::Write { atom, .. } => (Binding::Name(atom), true),
            GlobalName::LexicalLoad { declaration, .. } => {
                (Self::lexical(stage, declaration)?, false)
            }
            GlobalName::LexicalStore { declaration, .. } => {
                (Self::lexical(stage, declaration)?, true)
            }
            // `typeof name` reads the name, an unresolvable one as `undefined` where a read raises.
            GlobalName::Typeof { atom, .. } => {
                let binding = Binding::Name(atom);
                let read = self.read(stage, binding);
                if read != Slot::UNSET {
                    return answer(read);
                }
                // Only an absent host binding is a silent undefined. An
                // uninitialized lexical cell can still throw. The binding
                // read watches subsequent stores and invalidates this fact.
                if stage.closed() && !stage.escaped()
                    && stage.bindings().scopes.initial(binding) == Initial::Host
                    && stage.host_lacks(atom)
                {
                    self.effect = Some(Effect::Virtual);
                }
                return answer(super::super::abstract_objects::undefined());
            }
        };
        if !store {
            return answer(self.read(stage, binding));
        }
        let value = self.operand(source);
        self.store(stage, binding, value);
        answer(value)
    }

    /// A field definition is the abstract VM's definition (`Abstract::define`).
    fn protocol(
        &mut self,
        stage: &mut T,
        step: super::super::Protocol,
        operands: [Option<Register>; 2],
    ) -> Option<(AbstractValue, Type)> {
        match step {
            super::super::Protocol::Class(class) => self.class_protocol(stage.abstract_half(), class, operands),
            super::super::Protocol::Literal(literal) => self.literal_protocol(stage.abstract_half(), literal, operands),
            super::super::Protocol::GetIterator
            | super::super::Protocol::ForInStart
            | super::super::Protocol::IteratorClose
            | super::super::Protocol::AppendArray { .. }
            | super::super::Protocol::RestView { .. }
            | super::super::Protocol::ConstantFieldsHeld { .. }
            | super::super::Protocol::Value(_)
            | super::super::Protocol::Owned(_)
            | super::super::Protocol::Wasm(_) => None,
        }
    }

    /// `LoadNameCall` of a global: its binding, called with an `undefined` receiver.
    fn name_call(
        &mut self,
        stage: &mut T,
        atom: Atom,
        _site: u16,
    ) -> Option<[(AbstractValue, Type); 2]> {
        let stage = stage.abstract_half();
        let callee = self.read(stage, Binding::Name(atom));
        let this = constant_word(Constant::untyped(Value::UNDEFINED));
        Some([(callee.value, callee.ty), this])
    }

    /// A for-in's read of `base[key]`: any property of `base` (`Abstract::keyed_load`).
    fn enumerated_get(
        &mut self,
        stage: &mut T,
        base: Register,
        key: Register,
    ) -> Option<(AbstractValue, Type)> {
        let stage = stage.abstract_half();
        answer(stage.read_key(self.slot(base), self.slot(key), &self.stored).0)
    }

    /// A for-in's next key: a key the solve does not know, or the end.
    fn for_in_next(
        &mut self,
        _stage: &mut T,
        _state: Register,
    ) -> Option<(AbstractValue, Type)> {
        answer(Slot::ANY)
    }

    /// ToPropertyKey of `source`: a String or a Symbol, converting an object by code the solve
    /// does not see.
    fn property_key(
        &mut self,
        stage: &mut T,
        source: Register,
    ) -> Option<(AbstractValue, Type)> {
        let stage = stage.abstract_half();
        stage.converted([self.slot(source)]);
        let key =
            Type::language(crate::ValueType::String).join(Type::language(crate::ValueType::Symbol));
        Some((AbstractValue::TOP, key))
    }

    /// A load or store of the running function's own environment slot.
    fn local_step(
        &mut self,
        stage: &mut T,
        step: LocalStep,
        operand: Option<Register>,
    ) -> Option<(AbstractValue, Type)> {
        let stage = stage.abstract_half();
        let at = |slot| stage.bindings().scopes.slot(self.at.0, slot);
        match step {
            LocalStep::Load { slot } => {
                let binding = at(slot);
                let value = self.read(stage, binding);
                self.environment_access(stage, binding, value, false);
                answer(value)
            }
            LocalStep::Store { slot, .. } => {
                let (binding, value) = (at(slot), self.operand(operand));
                self.environment_access(stage, binding, value, true);
                self.store(stage, binding, value);
                answer(value)
            }
            LocalStep::ArgumentsLength { .. }
            | LocalStep::Argument { .. }
            | LocalStep::Clone { .. }
            | LocalStep::Read { .. }
            | LocalStep::Assign { .. }
            | LocalStep::Open { .. } => None,
        }
    }
}

impl AbstractFrame {
    /// A class step: a field definition is the abstract VM's define; the rest are the host's.
    fn class_protocol(
        &mut self,
        stage: &mut Abstract,
        class: super::super::protocol_classes::ClassStep,
        [first, second]: [Option<Register>; 2],
    ) -> Option<(AbstractValue, Type)> {
        match class {
            super::super::protocol_classes::ClassStep::DefineField { atom, .. } => {
                stage.define(self.operand(second), atom, self.operand(first));
                answer(Slot::ANY)
            }
            super::super::protocol_classes::ClassStep::DefineComputedField { .. }
            | super::super::protocol_classes::ClassStep::DefinePrivateField { .. }
            | super::super::protocol_classes::ClassStep::MarkPrivateName { .. }
            | super::super::protocol_classes::ClassStep::CheckPrivate { .. }
            | super::super::protocol_classes::ClassStep::PrivateIn { .. }
            | super::super::protocol_classes::ClassStep::SetFunctionName { .. }
            | super::super::protocol_classes::ClassStep::SetFunctionNameKey { .. }
            | super::super::protocol_classes::ClassStep::SetFunctionDebugName { .. }
            | super::super::protocol_classes::ClassStep::ValidateClassHeritage
            | super::super::protocol_classes::ClassStep::SuperCallCheck
            | super::super::protocol_classes::ClassStep::InitializeThis
            | super::super::protocol_classes::ClassStep::LoadCallee
            | super::super::protocol_classes::ClassStep::LoadImportMeta => None,
        }
    }

    /// A literal step: a property record's definition is the abstract VM's define method; the rest are the host's.
    fn literal_protocol(
        &mut self,
        stage: &mut Abstract,
        literal: super::super::protocol_literals::LiteralStep,
        [first, second]: [Option<Register>; 2],
    ) -> Option<(AbstractValue, Type)> {
        match literal {
            super::super::protocol_literals::LiteralStep::DefinePropertyRecord { mode, value: source } => {
                let descriptor = crate::api::DescriptorFields::for_definition(mode, self.slot(source));
                stage.define_method(self.at.0, self.operand(first), self.operand(second), descriptor)?;
                self.effect = Some(Effect::Virtual);
                answer(Slot::ANY)
            }
            super::super::protocol_literals::LiteralStep::Object
            | super::super::protocol_literals::LiteralStep::Array { .. }
            | super::super::protocol_literals::LiteralStep::ConstArray { .. }
            | super::super::protocol_literals::LiteralStep::ObjectPair { .. }
            | super::super::protocol_literals::LiteralStep::ObjectLiteral { .. }
            | super::super::protocol_literals::LiteralStep::LiteralTemplate { .. }
            | super::super::protocol_literals::LiteralStep::RegExp { .. }
            | super::super::protocol_literals::LiteralStep::CacheTemplate { .. }
            | super::super::protocol_literals::LiteralStep::LoadTemplate { .. }
            | super::super::protocol_literals::LiteralStep::DefineArrayElement { .. }
            | super::super::protocol_literals::LiteralStep::CopyDataProperties { .. }
            | super::super::protocol_literals::LiteralStep::Closure { .. } => None,
        }
    }
}
