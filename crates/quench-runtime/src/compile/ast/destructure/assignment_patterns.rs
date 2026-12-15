//! Destructuring compilation: assignment patterns.

use super::*;

impl FunctionCompiler<'_, '_> {
    pub(in crate::compile::ast) fn assign_pattern(
        &mut self,
        target: &AssignmentTarget<'_>,
        value: Register,
    ) {
        if let Some(simple) = target.as_simple_assignment_target() {
            let reference = self.prepare_assignment_reference(simple);
            let reference = self.canonicalize_assignment_reference(reference, true);
            self.store_assignment_reference(reference, value);
            return;
        }
        match target {
            AssignmentTarget::ArrayAssignmentTarget(array) => {
                self.assign_array_pattern(array, value, true)
            }
            AssignmentTarget::ObjectAssignmentTarget(object) => {
                self.assign_object_pattern(object, value)
            }
            _ => self
                .owner
                .reject(target.span(), "assignment pattern unsupported"),
        }
    }

    /// Assigns the properties of an object pattern from `value`, then its rest.
    /// Assigns the shorthand property `property` of an object pattern from `value`'s field of its
    /// name, through `selected`, and records its name as excluded from the rest.
    fn assign_shorthand_property(
        &mut self,
        property: &oxc_ast::ast::AssignmentTargetPropertyIdentifier<'_>,
        value: Register,
        selected: Register,
        excluded: &mut Vec<Register>,
    ) {
        let atom = self.owner.atom(property.binding.name.as_str());
        let reference = self.prepare_assignment_name(atom);
        excluded.push(self.literal(Constant::String(property.binding.name.as_str().into())));
        let cache = self.owner.cache_site();
        self.emit(
            Op::GetField,
            selected,
            Register::from_raw(FieldBase::register(value).0),
            Register::from_raw(cache),
            atom.raw(),
        );
        if let Some(init) = &property.init {
            self.assign_default_value_named(selected, init, Some(atom));
        }
        self.store_assignment_reference(reference, selected);
    }

    fn assign_object_pattern(
        &mut self,
        object: &oxc_ast::ast::ObjectAssignmentTarget<'_>,
        value: Register,
    ) {
        self.require_object_coercible(value);
        let mut excluded = Vec::with_capacity(object.properties.len());
        for property in &object.properties {
            let selected = self.reg();
            match property {
                AssignmentTargetProperty::AssignmentTargetPropertyIdentifier(property) => {
                    self.assign_shorthand_property(property, value, selected, &mut excluded);
                }
                AssignmentTargetProperty::AssignmentTargetPropertyProperty(property) => {
                    let Some((key, excluded_key)) = self.pattern_key(&property.name) else {
                        self.owner
                            .reject(property.span(), DESTRUCTURING_KEY_UNSUPPORTED);
                        continue;
                    };
                    let reference = self.prepare_maybe_default_reference(&property.binding);
                    excluded.push(excluded_key);
                    self.read_pattern_key(selected, value, key);
                    self.assign_maybe_default_prepared(&property.binding, selected, reference);
                }
            }
        }
        if let Some(rest) = &object.rest {
            let rest_value = self.assignment_object_rest(value, &excluded);
            self.assign_pattern(&rest.target, rest_value);
        }
    }

    pub(super) fn assign_iterator_element(
        &mut self,
        iterator: BindingIterator,
        element: &AssignmentTargetMaybeDefault<'_>,
    ) {
        if let AssignmentTargetMaybeDefault::AssignmentTargetWithDefault(default) = element
            && let Some(target) = default.binding.as_simple_assignment_target()
        {
            let reference = self.prepare_assignment_reference(target);
            let value = self.binding_iterator_step(iterator);
            let name = match target {
                SimpleAssignmentTarget::AssignmentTargetIdentifier(identifier) => {
                    Some(self.owner.atom(identifier.name.as_str()))
                }
                _ => None,
            };
            self.assign_default_value_named(value, &default.init, name);
            self.store_assignment_reference(reference, value);
            return;
        }
        if let Some(target) = element.as_assignment_target()
            && let Some(simple) = target.as_simple_assignment_target()
        {
            let reference = self.prepare_assignment_reference(simple);
            let value = self.binding_iterator_step(iterator);
            self.store_assignment_reference(reference, value);
            return;
        }
        let value = self.binding_iterator_step(iterator);
        self.assign_maybe_default(element, value);
    }

    pub(super) fn assign_maybe_default(
        &mut self,
        target: &AssignmentTargetMaybeDefault<'_>,
        value: Register,
    ) {
        match target {
            AssignmentTargetMaybeDefault::AssignmentTargetWithDefault(default) => {
                let name =
                    if let Some(SimpleAssignmentTarget::AssignmentTargetIdentifier(identifier)) =
                        default.binding.as_simple_assignment_target()
                    {
                        Some(self.owner.atom(identifier.name.as_str()))
                    } else {
                        None
                    };
                self.assign_default_value_named(value, &default.init, name);
                self.assign_pattern(&default.binding, value);
            }
            _ => {
                let Some(target) = target.as_assignment_target() else {
                    self.owner
                        .reject(target.span(), ASSIGNMENT_TARGET_UNSUPPORTED);
                    return;
                };
                self.assign_pattern(target, value);
            }
        }
    }

    pub(super) fn prepare_maybe_default_reference(
        &mut self,
        target: &AssignmentTargetMaybeDefault<'_>,
    ) -> Option<(AssignmentReference, Option<Atom>)> {
        let simple = match target {
            AssignmentTargetMaybeDefault::AssignmentTargetWithDefault(default) => {
                default.binding.as_simple_assignment_target()
            }
            _ => target
                .as_assignment_target()
                .and_then(AssignmentTarget::as_simple_assignment_target),
        }?;
        let name = match simple {
            SimpleAssignmentTarget::AssignmentTargetIdentifier(identifier) => {
                Some(self.owner.atom(identifier.name.as_str()))
            }
            _ => None,
        };
        Some((self.prepare_assignment_reference(simple), name))
    }

    pub(super) fn assign_maybe_default_prepared(
        &mut self,
        target: &AssignmentTargetMaybeDefault<'_>,
        value: Register,
        reference: Option<(AssignmentReference, Option<Atom>)>,
    ) {
        let Some((reference, name)) = reference else {
            self.assign_maybe_default(target, value);
            return;
        };
        if let AssignmentTargetMaybeDefault::AssignmentTargetWithDefault(default) = target {
            self.assign_default_value_named(value, &default.init, name);
        }
        self.store_assignment_reference(reference, value);
    }

    pub(super) fn assign_default_value_named(
        &mut self,
        value: Register,
        init: &Expression<'_>,
        name: Option<Atom>,
    ) {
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
        let fallback = self.expression(init);
        if let Some(name) = name
            && Self::anonymous_function_definition(init)
        {
            self.emit_function_name(fallback, name);
        }
        self.emit(Op::Move, value, fallback, Register::from_raw(0), 0);
        self.patch(skip);
    }

    pub(super) fn assignment_object_rest(
        &mut self,
        source: Register,
        excluded: &[Register],
    ) -> Register {
        self.emit_copy_data_properties(source, excluded)
    }

    /// An array pattern's assignment of `value`: its direct reads where `direct` and they apply
    /// (`direct_array_pattern`), else the iterator protocol.
    pub(super) fn assign_array_pattern(
        &mut self,
        array: &ArrayAssignmentTarget<'_>,
        value: Register,
        direct: bool,
    ) {
        let targets = if !direct
            || array.rest.is_some()
            || array.elements.is_empty()
            || array.elements.len() > crate::bytecode::ARRAY_PATTERN_MAX_ELEMENTS as usize
        {
            None
        } else {
            self.local_targets(&array.elements)
        };
        let direct = targets.map(|targets| self.direct_array_pattern(value, &targets, false));
        let iterator = self.binding_iterator(value);
        let (protected_start, error_atom) = self.begin_binding_iterator_protection(iterator);
        for element in &array.elements {
            if let Some(element) = element {
                self.assign_iterator_element(iterator, element);
            } else {
                self.binding_iterator_step(iterator);
            }
        }
        if let Some(rest) = &array.rest {
            self.assign_array_rest(iterator, rest);
        }
        self.end_binding_iterator_protection(iterator, protected_start, error_atom);
        if let Some(done) = direct {
            self.patch(done);
        }
    }

    /// The rest element of an array pattern: its value, the iterator's remainder, stored to the
    /// rest target (through a reference when it is a simple target).
    fn assign_array_rest(&mut self, iterator: BindingIterator, rest: &AssignmentTargetRest<'_>) {
        if let Some(target) = rest.target.as_simple_assignment_target() {
            let reference = self.prepare_assignment_reference(target);
            let reference = self.canonicalize_assignment_reference(reference, false);
            let rest_value = self.binding_iterator_rest(iterator);
            self.store_assignment_reference(reference, rest_value);
        } else {
            let rest_value = self.binding_iterator_rest(iterator);
            self.assign_pattern(&rest.target, rest_value);
        }
    }

    /// `[a, b] = [x, y]` whose value is discarded (`effect_expression`): an array pattern of locals only
    /// (`stores_locally`) and no rest, assigned an array literal of at least as many plain elements. The
    /// elements are evaluated in order into fresh registers; while `UNARY_FRESH_ARRAY_PATTERN` holds, the
    /// pattern's iteration of the array the literal would make runs no guest code, so the stores take the
    /// values with no array made. Else the array is made of the values and the pattern runs as written.
    /// `None` where the assignment is not of that form.
    pub(in crate::compile::ast) fn literal_array_pattern(
        &mut self,
        value: &AssignmentExpression<'_>,
    ) -> Option<Register> {
        let (array, literal) = literal_array_parts(value)?;
        if !literal_pattern_shape(array, literal) {
            return None;
        }
        let targets = self.local_targets(&array.elements)?;
        let expressions = literal_expressions(literal)?;
        // Each value in a register of its own: a store may overwrite a local an element read (`[a, b] = [b, a]`).
        let values = self.evaluate_into_fresh_registers(&expressions);
        let made = self.fresh_array_pattern_guard(values[0]);
        self.store_fresh_values(&targets, &values);
        let done = self.emit(
            Op::Jump,
            Register::from_raw(0),
            Register::from_raw(0),
            Register::from_raw(0),
            0,
        );
        self.patch(made);
        let made = self.make_array_of(&values);
        // The made array's iteration is not intact either: the protocol, with no direct reads.
        self.assign_array_pattern(array, made, false);
        self.patch(done);
        Some(made)
    }

    /// The fresh-array guard of `literal_array_pattern`: a jump past the direct stores taken when
    /// `UNARY_FRESH_ARRAY_PATTERN` does not hold for `first`.
    fn fresh_array_pattern_guard(&mut self, first: Register) -> usize {
        let fits = self.reg();
        self.emit(
            Op::Unary,
            fits,
            first,
            Register::from_raw(0),
            crate::bytecode::UNARY_FRESH_ARRAY_PATTERN,
        );
        self.emit(
            Op::JumpFalse,
            fits,
            Register::from_raw(0),
            Register::from_raw(0),
            0,
        )
    }

    /// Stores each fresh value into the local its element targets, in order.
    fn store_fresh_values(&mut self, targets: &[Option<Atom>], values: &[Register]) {
        for (target, value) in targets.iter().zip(values) {
            if let Some(atom) = *target {
                self.store_atom_with_initialization(atom, *value, false);
            }
        }
    }

    /// The local each element of an array pattern stores to (`None` for an elision), when every
    /// element is an elision or a plain identifier that `stores_locally` accepts.
    fn local_targets(
        &mut self,
        elements: &[Option<AssignmentTargetMaybeDefault<'_>>],
    ) -> Option<Vec<Option<Atom>>> {
        elements
            .iter()
            .map(|element| match element {
                None => Some(None),
                Some(AssignmentTargetMaybeDefault::AssignmentTargetIdentifier(identifier)) => {
                    let atom = self.owner.atom(identifier.name.as_str());
                    self.stores_locally(atom, false).then_some(Some(atom))
                }
                Some(_) => None,
            })
            .collect()
    }

    /// Each expression evaluated in order into a fresh register.
    fn evaluate_into_fresh_registers(&mut self, expressions: &[&Expression<'_>]) -> Vec<Register> {
        expressions
            .iter()
            .map(|expression| {
                let register = self.reg();
                self.expression_into(expression, register);
                register
            })
            .collect()
    }

    /// A fresh array holding `values` in order.
    fn make_array_of(&mut self, values: &[Register]) -> Register {
        let made = self.reg();
        self.emit(
            Op::MakeArray,
            made,
            Register::from_raw(0),
            Register::from_raw(0),
            values.len() as u32,
        );
        for (index, value) in values.iter().enumerate() {
            self.emit(
                Op::DefineArrayElement,
                *value,
                made,
                Register::from_raw(0),
                index as u32,
            );
        }
        made
    }

    /// The direct reads of an array pattern whose `targets` (an atom, or `None` for an
    /// elision) each store only a local (`stores_locally`): while its `UNARY_ARRAY_PATTERN` test holds,
    /// the pattern's iteration runs no guest code and its close calls nothing, so it is the
    /// reads of `value`'s elements `0..targets.len()` and the stores, in order; else it jumps
    /// to the iterator protocol the caller emits next. Every element is read before the first
    /// store, which may overwrite `value`'s register (`[a, b] = a`). Returns the jump past the
    /// protocol, for the caller to patch after it.
    pub(super) fn direct_array_pattern(
        &mut self,
        value: Register,
        targets: &[Option<Atom>],
        initializing: bool,
    ) -> usize {
        let fits = self.reg();
        self.emit(
            Op::Unary,
            fits,
            value,
            Register::from_raw(0),
            crate::bytecode::UNARY_ARRAY_PATTERN + targets.len() as u32 - 1,
        );
        let protocol = self.emit(
            Op::JumpFalse,
            fits,
            Register::from_raw(0),
            Register::from_raw(0),
            0,
        );
        self.store_pattern_elements(value, targets, initializing);
        let done = self.emit(
            Op::Jump,
            Register::from_raw(0),
            Register::from_raw(0),
            Register::from_raw(0),
            0,
        );
        self.patch(protocol);
        done
    }

    /// Reads every element of `value` the pattern names, then stores each into its target, so
    /// no store overwrites an element that is still unread.
    fn store_pattern_elements(
        &mut self,
        value: Register,
        targets: &[Option<Atom>],
        initializing: bool,
    ) {
        let elements = self.read_pattern_elements(value, targets);
        for (atom, element) in elements {
            self.store_atom_with_initialization(atom, element, initializing);
        }
    }

    /// Reads each named element of the array in `value` into its own register, by index, in order.
    fn read_pattern_elements(&mut self, value: Register, targets: &[Option<Atom>]) -> Vec<(Atom, Register)> {
        let mut elements = Vec::with_capacity(targets.len());
        for (index, target) in targets.iter().enumerate() {
            let Some(atom) = *target else { continue };
            let element = self.reg();
            let key = self.literal(Constant::Number(index as f64));
            self.emit(Op::GetIndex, element, value, key, 0);
            elements.push((atom, element));
        }
        elements
    }
}

/// The array pattern and the array literal of a plain assignment `[..] = [..]`, else `None`.
fn literal_array_parts<'b, 'a>(
    value: &'b AssignmentExpression<'a>,
) -> Option<(&'b ArrayAssignmentTarget<'a>, &'b ArrayExpression<'a>)> {
    if value.operator != AssignmentOperator::Assign {
        return None;
    }
    let AssignmentTarget::ArrayAssignmentTarget(array) = &value.left else {
        return None;
    };
    let Expression::ArrayExpression(literal) = &value.right else {
        return None;
    };
    Some((array, literal))
}

/// Whether an array literal can feed `array`'s pattern directly: no rest, a non-empty pattern
/// within the element limit, and at least as many literal elements as pattern elements.
fn literal_pattern_shape(array: &ArrayAssignmentTarget<'_>, literal: &ArrayExpression<'_>) -> bool {
    !(array.rest.is_some()
        || array.elements.is_empty()
        || array.elements.len() > crate::bytecode::ARRAY_PATTERN_MAX_ELEMENTS as usize
        || literal.elements.len() < array.elements.len()
        || literal.elements.len() > u16::MAX as usize)
}

/// The plain expressions of an array literal's elements, or `None` when one is a spread or hole.
fn literal_expressions<'a, 'b>(
    literal: &'a ArrayExpression<'b>,
) -> Option<Vec<&'a Expression<'b>>> {
    literal
        .elements
        .iter()
        .map(ArrayExpressionElement::as_expression)
        .collect()
}
