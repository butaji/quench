//! Destructuring compilation: binding patterns.

use super::*;
use crate::bytecode::Operations as _;

impl FunctionCompiler<'_, '_> {
    pub(in crate::compile::ast) fn bind_pattern(
        &mut self,
        pattern: &BindingPattern<'_>,
        value: Register,
    ) {
        self.bind_pattern_with_reference(pattern, value, None);
    }

    pub(in crate::compile::ast) fn bind_pattern_with_reference(
        &mut self,
        pattern: &BindingPattern<'_>,
        value: Register,
        reference: Option<Register>,
    ) {
        match pattern {
            BindingPattern::BindingIdentifier(id) => {
                let atom = self.owner.atom(id.name.as_str());
                if let Some(reference) = reference {
                    let store = if self.strict {
                        Op::StoreResolvedNameStrict
                    } else {
                        Op::StoreResolvedName
                    };
                    self.emit(store, value, reference, Register::from_raw(0), atom.raw());
                } else {
                    self.initialize_atom(atom, value);
                }
            }
            BindingPattern::ObjectPattern(object) => self.bind_object_pattern(object, value),
            BindingPattern::ArrayPattern(array) => self.bind_array_pattern(array, value, reference),
            BindingPattern::AssignmentPattern(assignment) => {
                self.bind_defaulted_pattern(assignment, value, reference)
            }
        }
    }

    /// Binds `assignment.left` from `value`, or from its default `assignment.right` when `value`
    /// is `undefined`; an anonymous function default takes the bound name.
    fn bind_defaulted_pattern(
        &mut self,
        assignment: &AssignmentPattern<'_>,
        value: Register,
        reference: Option<Register>,
    ) {
        let selected = self.reg();
        self.emit(Op::Move, selected, value, Register::from_raw(0), 0);
        let undefined = self.literal(Constant::Undefined);
        let missing = self.emit_binary(
            BinaryOperator::StrictEquality as u32,
            Operand::register(value),
            Operand::register(undefined),
        );
        let skip = self.emit(
            Op::JumpFalse,
            missing,
            Register::from_raw(0),
            Register::from_raw(0),
            0,
        );
        let fallback = self.expression(&assignment.right);
        if let BindingPattern::BindingIdentifier(identifier) = &assignment.left
            && Self::anonymous_function_definition(&assignment.right)
        {
            let name = self.owner.atom(identifier.name.as_str());
            self.emit_function_name(fallback, name);
        }
        self.emit(Op::Move, selected, fallback, Register::from_raw(0), 0);
        self.patch(skip);
        self.bind_pattern_with_reference(&assignment.left, selected, reference);
    }

    /// Binds an object pattern's properties from `value`, then its rest element.
    fn bind_object_pattern(&mut self, object: &ObjectPattern<'_>, value: Register) {
        self.require_object_coercible(value);
        let mut excluded = Vec::with_capacity(object.properties.len());
        for property in &object.properties {
            let dst = self.reg();
            let Some((key, excluded_key)) = self.pattern_key(&property.key) else {
                self.owner
                    .reject(property.span, DESTRUCTURING_KEY_UNSUPPORTED);
                continue;
            };
            excluded.push(excluded_key);
            let reference = self.resolve_binding_pattern(&property.value);
            self.read_pattern_key(dst, value, key);
            self.bind_pattern_with_reference(&property.value, dst, reference);
        }
        if let Some(rest) = &object.rest {
            let rest_value = self.emit_copy_data_properties(value, &excluded);
            self.bind_pattern(&rest.argument, rest_value);
        }
    }

    /// The element targets a direct read of `array` stores to, where its elements are holes or
    /// plain locals that stay in the frame. `None` where the pattern needs the iterator.
    fn direct_array_targets(
        &mut self,
        array: &ArrayPattern<'_>,
        reference: Option<Register>,
    ) -> Option<Vec<Option<Atom>>> {
        if array.rest.is_some()
            || reference.is_some()
            || array.elements.is_empty()
            || array.elements.len() > crate::bytecode::ARRAY_PATTERN_MAX_ELEMENTS as usize
        {
            None
        } else {
            array
                .elements
                .iter()
                .map(|element| match element {
                    None => Some(None),
                    Some(BindingPattern::BindingIdentifier(identifier)) => {
                        let atom = self.owner.atom(identifier.name.as_str());
                        self.stores_locally(atom, true).then_some(Some(atom))
                    }
                    Some(_) => None,
                })
                .collect::<Option<Vec<_>>>()
        }
    }

    /// Binds an array pattern's elements from `value`, through a direct read where the pattern
    /// allows one, else through the iterator.
    fn bind_array_pattern(
        &mut self,
        array: &ArrayPattern<'_>,
        value: Register,
        reference: Option<Register>,
    ) {
        let targets = self.direct_array_targets(array, reference);
        let direct = targets.map(|targets| self.direct_array_pattern(value, &targets, true));
        let iterator = self.binding_iterator(value);
        let (protected_start, error_atom) = self.begin_binding_iterator_protection(iterator);
        for element in &array.elements {
            let dst = self.binding_iterator_step(iterator);
            if let Some(element) = element {
                self.bind_pattern(element, dst);
            }
        }
        if let Some(rest) = &array.rest {
            let rest_value = self.binding_iterator_rest(iterator);
            self.bind_pattern(&rest.argument, rest_value);
        }
        self.end_binding_iterator_protection(iterator, protected_start, error_atom);
        if let Some(done) = direct {
            self.patch(done);
        }
    }

    /// Evaluates destructuring property key `key`: the read it names (`read_pattern_key`) and
    /// the property key a rest element excludes. A literal naming an array index reads its
    /// integer (`literal_index_key`), a static name its atom, and any other expression's value
    /// converts to a property key once, before the property's target is resolved.
    pub(super) fn pattern_key(&mut self, key: &PropertyKey<'_>) -> Option<(PatternKey, Register)> {
        if let Some(index) = key.as_expression().and_then(Self::literal_index_key) {
            let excluded = self.literal(Constant::String(index.to_string().into()));
            return Some((
                PatternKey::Index(self.literal(Constant::Number(f64::from(index)))),
                excluded,
            ));
        }
        if let Some(name) = Self::static_key(key) {
            let excluded = self.literal(Constant::String(name.into()));
            return Some((PatternKey::Named(self.owner.atom(name)), excluded));
        }
        let raw = self.expression(key.as_expression()?);
        let converted = self.reg();
        self.emit(Op::ToPropertyKey, converted, raw, Register::from_raw(0), 0);
        Some((PatternKey::Index(converted), converted))
    }

    /// Reads the property `key` names (`pattern_key`) of `value` into `dst`.
    pub(super) fn read_pattern_key(&mut self, dst: Register, value: Register, key: PatternKey) {
        match key {
            PatternKey::Index(key) => {
                self.emit(Op::GetIndex, dst, value, key, 0);
            }
            PatternKey::Named(atom) => {
                let cache = self.owner.cache_site();
                self.get_field(dst, value, cache, atom);
            }
        }
    }

    pub(super) fn require_object_coercible(&mut self, value: Register) {
        let null = self.literal(Constant::Null);
        let is_null = self.emit_binary(
            BinaryOperator::StrictEquality as u32,
            Operand::register(value),
            Operand::register(null),
        );
        let skip_null = self.emit(
            Op::JumpFalse,
            is_null,
            Register::from_raw(0),
            Register::from_raw(0),
            0,
        );
        self.throw_object_coercion();
        let end = self.emit(
            Op::Jump,
            Register::from_raw(0),
            Register::from_raw(0),
            Register::from_raw(0),
            0,
        );
        self.patch(skip_null);
        let undefined = self.literal(Constant::Undefined);
        let is_undefined = self.emit_binary(
            BinaryOperator::StrictEquality as u32,
            Operand::register(value),
            Operand::register(undefined),
        );
        let skip_undefined = self.emit(
            Op::JumpFalse,
            is_undefined,
            Register::from_raw(0),
            Register::from_raw(0),
            0,
        );
        self.throw_object_coercion();
        self.patch(end);
        self.patch(skip_undefined);
    }

    pub(in crate::compile::ast) fn resolve_binding_pattern(
        &mut self,
        pattern: &BindingPattern<'_>,
    ) -> Option<Register> {
        let target = match pattern {
            BindingPattern::BindingIdentifier(id) => Some(id.name.as_str()),
            BindingPattern::AssignmentPattern(assignment) => match &assignment.left {
                BindingPattern::BindingIdentifier(id) => Some(id.name.as_str()),
                _ => None,
            },
            _ => None,
        };
        let name = target?;
        if self.with_depth == 0 {
            return None;
        }
        let atom = self.owner.atom(name);
        let dst = self.reg();
        let cache = self.owner.cache_site();
        self.emit(Op::ResolveName, dst, Register::from_raw(0), Register::from_raw(cache), atom.raw());
        Some(dst)
    }

    pub(super) fn throw_object_coercion(&mut self) {
        let constructor = self.load_name(crate::bytecode::INTRINSIC_TYPE_ERROR_BINDING);
        let message = self.literal(Constant::String(
            "cannot destructure null or undefined".into(),
        ));
        let argument = self.reg();
        self.emit(Op::Move, argument, message, Register::from_raw(0), 0);
        let error = self.reg();
        self.emit(Op::Construct, error, constructor, argument, 1);
        self.emit(
            Op::Throw,
            error,
            Register::from_raw(0),
            Register::from_raw(0),
            0,
        );
    }
}
