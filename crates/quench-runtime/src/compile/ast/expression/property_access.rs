//! Expression compilation: property access.

use crate::bytecode::Operations as _;
use super::*;
use crate::bytecode::Emit;

impl FunctionCompiler<'_, '_> {
    pub(in crate::compile::ast) fn static_get(
        &mut self,
        object: &Expression<'_>,
        key: &str,
    ) -> Register {
        if key == LENGTH
            && let Some(slot) = self.arguments_binding_slot(object)
        {
            return self.arguments_length_get(slot);
        }
        if matches!(object, Expression::Super(_)) {
            self.load_this_for_super();
        }
        if let Expression::StaticMemberExpression(inner) = object
            && matches!(&inner.object, Expression::ThisExpression(_))
            && self.this_override.is_none()
        {
            return self.this_nested_field_get(inner, key);
        }
        let dst = self.reg();
        let atom = self.owner.atom(key);
        let cache = self.owner.cache_site();
        let base = if matches!(object, Expression::ThisExpression(_)) {
            self.this_field_base()
        } else {
            FieldBase::register(self.expression(object))
        };
        self.emit_get_field(dst, base.0, cache, atom.raw());
        dst
    }

    /// The base a field of `this` is read through: the frame's own `this`, or the register an override holds it in.
    pub(in crate::compile::ast) fn this_field_base(&self) -> FieldBase {
        self.this_override
            .map(FieldBase::register)
            .unwrap_or(FieldBase::THIS)
    }

    /// `this.first.key`: one read of `key` from the object `this.first` (a nested field site
    /// that keeps `first`'s source offset).
    fn this_nested_field_get(&mut self, inner: &StaticMemberExpression<'_>, key: &str) -> Register {
        let dst = self.reg();
        let first = self.owner.atom(inner.property.name.as_str());
        let second = self.owner.atom(key);
        let site = self.owner.cache_site();
        let second_site = self.owner.cache_site();
        let access = self.field_site(FieldBase::THIS, (first, site), Some((second, second_site)));
        let first_offset = self.owner.source_offset(inner.property.span.start);
        self.owner.sites.field_sites[access as usize].sources[0] =
            FieldSite::source_word(Some(first_offset));
        self.emit_get_field(dst, FieldBase::NESTED, 0, access);
        dst
    }

    pub(in crate::compile::ast) fn field_site(
        &mut self,
        base: FieldBase,
        first: (Atom, u16),
        second: Option<(Atom, u16)>,
    ) -> u32 {
        let site = self.owner.sites.field_sites.len() as u32;
        self.owner.sites.field_sites.push(FieldSite {
            base,
            first,
            second,
            sink: None,
            sources: [
                FieldSite::source_word(self.current_source_position),
                FieldSite::source_word(second.and(self.current_source_position)),
                FieldSite::NO_SOURCE,
            ],
        });
        site
    }

    pub(crate) fn emit_binary(&mut self, op: u32, left: Operand, right: Operand) -> Register {
        let (op, left, right) = constant_right(op, left, right);
        let dst = self.reg();
        Emit::emit_binary(self, dst, left, right, op);
        dst
    }

    /// The array index a literal property key names, when it fits an integer value: `0`
    /// and `"0"` name one element, whose integer-keyed `GetIndex` reads skip the named
    /// lookup an index-named string key takes. Converting such a literal to a property key
    /// observes nothing, so the integer stands for the key it names.
    pub(in crate::compile::ast) fn literal_index_key(key: &Expression<'_>) -> Option<i32> {
        let index = match key {
            Expression::NumericLiteral(value) => {
                let index = value.value as u32;
                (f64::from(index).to_bits() == value.value.to_bits()).then_some(index)?
            }
            Expression::StringLiteral(value) => crate::vm::array_index(value.value.as_str())?,
            _ => return None,
        };
        i32::try_from(index).ok()
    }

    pub(in crate::compile::ast) fn computed_get(
        &mut self,
        object: &Expression<'_>,
        key: &Expression<'_>,
    ) -> Register {
        let object_expression = object;
        if let Some(slot) = self.arguments_binding_slot(object) {
            return self.arguments_element_get(slot, key);
        }
        if matches!(object, Expression::Super(_)) {
            self.load_this_for_super();
        }
        let object = self.computed_object(object);
        if let Some(dst) = self.static_key_get(object, key) {
            return dst;
        }
        if let Some(state) = self.enumerated_state(object_expression, key) {
            let key = self.expression(key);
            let state = self.load_atom(state);
            let dst = self.reg();
            let pair = crate::bytecode::ImmediateLayout::register_pair_immediate(state, state);
            self.emit(Op::GetEnumerated, dst, object, key, pair);
            return dst;
        }
        let key = self.last_operand(key);
        let dst = self.reg();
        self.emit(Op::GetIndex, dst, object, key, 0);
        dst
    }

    /// The `length` of the `arguments` binding in `slot` (`ArgumentsLength`).
    fn arguments_length_get(&mut self, slot: u16) -> Register {
        let dst = self.reg();
        self.emit(
            Op::ArgumentsLength,
            dst,
            Register::from_raw(0),
            Register::from_raw(0),
            u32::from(slot),
        );
        dst
    }

    /// Loads the frame's `this` ahead of a `super` access (`LoadThis`), into a fresh register.
    fn load_this_for_super(&mut self) {
        let receiver = self.reg();
        self.emit(
            Op::LoadThis,
            receiver,
            Register::from_raw(0),
            Register::from_raw(0),
            0,
        );
    }

    /// The element of the `arguments` binding in `slot` that `key` names (`ArgumentGet`).
    fn arguments_element_get(&mut self, slot: u16, key: &Expression<'_>) -> Register {
        let key = self.last_operand(key);
        let dst = self.reg();
        self.emit(
            Op::ArgumentGet,
            dst,
            key,
            Register::from_raw(0),
            u32::from(slot),
        );
        dst
    }

    /// A computed read of `object` whose key is static: an integer index read or a named field
    /// read. `None` when the key is dynamic.
    fn static_key_get(&mut self, object: Register, key: &Expression<'_>) -> Option<Register> {
        match self.static_property_key(key)? {
            StaticKey::Index(index) => {
                let (dst, index) = (self.reg(), self.literal(Constant::Number(f64::from(index))));
                self.emit(Op::GetIndex, dst, object, index, 0);
                Some(dst)
            }
            StaticKey::Name(_) => {
                let dst = self.reg();
                self.static_field_read(dst, object, key);
                Some(dst)
            }
        }
    }

    /// The object a computed read addresses: a `super` base's prototype when the read has no
    /// static or home object of its own, else the object's value.
    fn computed_object(&mut self, object: &Expression<'_>) -> Register {
        if matches!(object, Expression::Super(_)) && !self.supers.static_ && !self.supers.home {
            let base = self.expression(object);
            let prototype = self.reg();
            let atom = self.owner.atom("prototype");
            let cache = self.owner.cache_site();
            self.get_field(prototype, base, cache, atom);
            prototype
        } else {
            self.expression(object)
        }
    }

    /// The state's hidden local of the innermost for-in whose body this read `o[k]` is in, where
    /// `o` and `k` are the identifiers it lists and binds; the row guards they still are.
    pub(super) fn enumerated_state(
        &self,
        object: &Expression<'_>,
        key: &Expression<'_>,
    ) -> Option<Atom> {
        let (Expression::Identifier(object), Expression::Identifier(key)) = (object, key) else {
            return None;
        };
        self.enumerations
            .iter()
            .rev()
            .find(|enumeration| {
                enumeration.object == object.name.as_str() && enumeration.key == key.name.as_str()
            })
            .map(|enumeration| enumeration.state)
    }

    pub(in crate::compile::ast) fn emit_set_field(
        &mut self,
        value: Register,
        object: Register,
        site: u16,
        atom: Atom,
    ) {
        if self.strict {
            self.emit_set_field_strict(value, object, site, atom);
        } else {
            Emit::emit_set_field(self, value, object, site, atom);
        }
    }

    pub(in crate::compile::ast) fn emit_set_this_field(
        &mut self,
        value: Register,
        site: u16,
        atom: Atom,
    ) {
        if self.strict {
            self.emit_set_this_field_strict(value, site, atom);
        } else {
            Emit::emit_set_this_field(self, value, site, atom);
        }
    }

    /// Compiles an expression whose value is discarded. A postfix update then needs no
    /// separate ToNumeric of the old value: `IncDec` performs the conversion itself.
    pub(in crate::compile) fn effect_expression(
        &mut self,
        expression: &Expression<'_>,
    ) -> Register {
        match expression {
            Expression::UpdateExpression(value) => self.update(value, false),
            Expression::AssignmentExpression(value)
                if let Some(register) = self.literal_array_pattern(value) =>
            {
                register
            }
            _ => self.expression(expression),
        }
    }

    /// The source offset an update's store is attributed to: the target for a prefix, else the
    /// operator's delimiter.
    fn update_write_source(&mut self, value: &UpdateExpression<'_>) -> u32 {
        if value.prefix {
            match &value.argument {
                SimpleAssignmentTarget::StaticMemberExpression(member) => {
                    self.static_access_source_offset(member)
                }
                SimpleAssignmentTarget::ComputedMemberExpression(member) => {
                    self.computed_access_source_offset(member)
                }
                SimpleAssignmentTarget::PrivateFieldExpression(member) => member.field.span.start,
                _ => value.argument.span().start,
            }
        } else {
            self.owner.source_delimiter(
                value.argument.span().end,
                value.span.end,
                value
                    .operator
                    .as_str()
                    .chars()
                    .next()
                    .expect("update operator"),
            )
        }
    }

    pub(in crate::compile::ast) fn update(
        &mut self,
        value: &UpdateExpression<'_>,
        result_used: bool,
    ) -> Register {
        let write_source = self.update_write_source(value);
        let last_operand = std::mem::take(&mut self.last_operand);
        // An update reads the name at once, so its reference is settled.
        let reference = self.prepare_assignment_reference_settled(&value.argument, true);
        if let AssignmentReference::Abrupt(result) = reference {
            return result;
        }
        let reference = self.canonicalize_assignment_reference(reference, true);
        // The old value feeds the increment at once.
        self.last_operand = true;
        let old = self.load_assignment_reference(reference);
        self.last_operand = false;
        // A prefix update of a promoted local whose value its consumer takes at once, or
        // whose value is unused, increments the register in place.
        if value.prefix && (last_operand || !result_used) && self.is_promoted_register(old) {
            self.increment_in_place(value, old, write_source, reference);
            return old;
        }
        // A postfix update whose value is used yields the old value after ToNumeric.
        let numeric_old = if value.prefix || !result_used {
            old
        } else {
            let numeric_old = self.reg();
            self.emit(Op::ToNumeric, numeric_old, old, Register::from_raw(0), 0);
            numeric_old
        };
        self.store_incremented(value, numeric_old, write_source, reference, result_used)
    }

    /// Increments the promoted register `old` in place and stores it to the update's reference: a
    /// prefix update whose value its consumer takes at once, or whose value is unused.
    fn increment_in_place(
        &mut self,
        value: &UpdateExpression<'_>,
        old: Register,
        write_source: u32,
        reference: AssignmentReference,
    ) {
        self.emit(
            Op::IncDec,
            old,
            old,
            Register::from_raw(0),
            u32::from(value.operator as u8),
        );
        self.with_source_offset(write_source, |compiler| {
            compiler.store_assignment_reference(reference, old)
        });
    }

    /// Increments `numeric_old` into a fresh register, stores it to the update's reference at its
    /// source position, and yields the new value for a prefix or unused update, else `numeric_old`.
    fn store_incremented(
        &mut self,
        value: &UpdateExpression<'_>,
        numeric_old: Register,
        write_source: u32,
        reference: AssignmentReference,
        result_used: bool,
    ) -> Register {
        let next = self.reg();
        self.emit(
            Op::IncDec,
            next,
            numeric_old,
            Register::from_raw(0),
            u32::from(value.operator as u8),
        );
        self.with_source_offset(write_source, |compiler| {
            compiler.store_assignment_reference(reference, next)
        });
        if value.prefix || !result_used {
            next
        } else {
            numeric_old
        }
    }

    pub(in crate::compile::ast) fn binary(&mut self, value: &BinaryExpression<'_>) -> Register {
        if let Some(constant) = self.static_binary(value) {
            return self.literal(constant);
        }
        if let Some(done) = self.typeof_test(value).or_else(|| self.string_chain(value)) {
            return done;
        }
        let (left, right) = self.binary_operands(value);
        self.emit_binary(value.operator as u32, left, right)
    }

    /// The operands of `value`: a static one as a constant, a register local as itself.
    pub(super) fn binary_operands(&mut self, value: &BinaryExpression<'_>) -> (Operand, Operand) {
        // A static right operand evaluates nothing, so the left one is the last the operator takes
        // (`--n >= 0` decrements `n` in place and compares it).
        let right_static = self.static_value(&value.right);
        let left = match self.static_value(&value.left) {
            Some(constant) => self.constant_operand(constant),
            None if right_static.is_some() => Operand::register(self.last_operand(&value.left)),
            None => Operand::register(self.expression(&value.left)),
        };
        let right = if let Some(constant) = right_static {
            self.constant_operand(constant)
        } else if let Expression::Identifier(identifier) = &value.right
            && let Some(operand) = self.local_operand(identifier.name.as_str())
        {
            operand
        } else {
            Operand::register(self.last_operand(&value.right))
        };
        (left, right)
    }

    pub(in crate::compile::ast) fn constant_operand(&mut self, constant: Constant) -> Operand {
        let index = self.owner.constant(constant);
        Operand::constant(index).unwrap_or_else(|| {
            let register = self.reg();
            self.emit(
                Op::LoadConst,
                register,
                Register::from_raw(0),
                Register::from_raw(0),
                index,
            );
            Operand::register(register)
        })
    }

    pub(super) fn local_operand(&mut self, name: &str) -> Option<Operand> {
        let source = self.owner.atom(name);
        let compiler_binding = self.is_compiler_binding(source);
        let lexical = self.active_lexical_binding(source);
        if lexical.is_none()
            && !compiler_binding
            && self.with_depth != self.modes.inherited_with_depth
        {
            return None;
        }
        // Only a local held in a register: the lane reads no frame-slot operand, so a
        // slot's load runs as its own instruction (`LoadLocal`) instead.
        let atom = lexical.unwrap_or(source);
        self.local_register(atom).map(Operand::register)
    }

    pub(crate) fn load_this_value(&mut self) -> Register {
        let dst = self.reg();
        if let Some(this) = self.this_override {
            self.emit(Op::Move, dst, this, Register::from_raw(0), 0);
        } else {
            self.emit(
                Op::LoadThis,
                dst,
                Register::from_raw(0),
                Register::from_raw(0),
                0,
            );
        }
        dst
    }
}
