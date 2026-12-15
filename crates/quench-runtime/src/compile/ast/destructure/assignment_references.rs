//! Destructuring compilation: assignment references.

use super::*;
use crate::bytecode::Emit as _;

impl FunctionCompiler<'_, '_> {
    pub(in crate::compile::ast) fn load_assignment_reference(
        &mut self,
        reference: AssignmentReference,
    ) -> Register {
        match reference {
            AssignmentReference::Abrupt(result) => result,
            AssignmentReference::Name { atom, environment } => {
                self.load_name_reference(atom, environment)
            }
            AssignmentReference::ThisField(atom) => self.load_field(self.this_field_base(), atom),
            AssignmentReference::Field { object, atom, .. } => {
                self.load_field(FieldBase::register(object), atom)
            }
            AssignmentReference::SuperField {
                base,
                key,
                receiver,
            } => self.super_get(base, key, receiver),
            AssignmentReference::PrivateField { object, atom } => {
                self.load_field(FieldBase::register(object), atom)
            }
            AssignmentReference::Index { object, key } => self.load_index(object, key),
            AssignmentReference::SuperIndex {
                base,
                key,
                receiver,
            } => self.super_get(base, key, receiver),
        }
    }

    /// Reads the binding `atom` into a fresh register: through the resolved `environment` when the name
    /// resolves at run time, otherwise as an ordinary name.
    fn load_name_reference(&mut self, atom: Atom, environment: Option<Register>) -> Register {
        let Some(environment) = environment else {
            return self.load_atom(atom);
        };
        let value = self.reg();
        self.emit(
            Op::LoadResolvedName,
            value,
            environment,
            Register::from_raw(u16::from(self.strict)),
            atom.raw(),
        );
        value
    }

    /// Reads the element `key` of the object `object` into a fresh register.
    fn load_index(&mut self, object: Register, key: Register) -> Register {
        let value = self.reg();
        self.emit(Op::GetIndex, value, object, key, 0);
        value
    }

    /// Reads the field `atom` of the object `base` names into a fresh register.
    fn load_field(&mut self, base: FieldBase, atom: Atom) -> Register {
        let value = self.reg();
        let cache = self.owner.cache_site();
        self.emit_get_field(value, base.0, cache, atom.raw());
        value
    }

    pub(super) fn assignment_identifier_name(
        &mut self,
        target: &AssignmentTarget<'_>,
    ) -> Option<Atom> {
        let SimpleAssignmentTarget::AssignmentTargetIdentifier(identifier) =
            target.as_simple_assignment_target()?
        else {
            return None;
        };
        let span = target.span();
        let source = self
            .owner
            .text
            .get(span.start as usize..span.end as usize)?
            .trim();
        let before = self.owner.text[..span.start as usize]
            .trim_end()
            .chars()
            .next_back();
        let after = self.owner.text[span.end as usize..]
            .trim_start()
            .chars()
            .next();
        if before == Some('(') && after == Some(')') {
            return None;
        }
        (source == identifier.name.as_str()).then(|| self.owner.atom(source))
    }

    pub(in crate::compile::ast) fn canonicalize_assignment_reference(
        &mut self,
        reference: AssignmentReference,
        require_object: bool,
    ) -> AssignmentReference {
        match reference {
            AssignmentReference::Index { object, key } => {
                if require_object {
                    self.emit_require_object_coercible(object);
                }
                AssignmentReference::Index { object, key }
            }
            AssignmentReference::SuperIndex {
                base,
                key,
                receiver,
            } => {
                if require_object {
                    self.emit_require_object_coercible(base);
                }
                let converted = self.reg();
                self.emit(Op::ToPropertyKey, converted, key, Register::from_raw(0), 0);
                AssignmentReference::SuperIndex {
                    base,
                    key: converted,
                    receiver,
                }
            }
            other => other,
        }
    }

    /// Throws unless the value in `object` is coercible to an object (`RequireObjectCoercible`).
    fn emit_require_object_coercible(&mut self, object: Register) {
        self.emit(
            Op::RequireObjectCoercible,
            Register::from_raw(0),
            object,
            Register::from_raw(0),
            0,
        );
    }

    pub(in crate::compile::ast) fn prepare_assignment_reference(
        &mut self,
        target: &SimpleAssignmentTarget<'_>,
    ) -> AssignmentReference {
        self.prepare_assignment_reference_settled(target, false)
    }

    /// `prepare_assignment_reference` where `settled` holds when no guest code can run between the
    /// reference's resolution and a read of the name that throws where it is unresolvable
    /// (`strict_global_name_settled`): a compound or update assignment, which reads the name at once,
    /// or a plain one whose right side reads it first or runs no guest code. A strict store to a global
    /// name then needs no captured reference: the name resolves the same at the store as it did there.
    pub(in crate::compile::ast) fn prepare_assignment_reference_settled(
        &mut self,
        target: &SimpleAssignmentTarget<'_>,
        settled: bool,
    ) -> AssignmentReference {
        if let Some(call) = crate::compile::annex_b_targets::call_target(target) {
            return AssignmentReference::Abrupt(self.throw_invalid_call_assignment(call));
        }
        match target {
            SimpleAssignmentTarget::AssignmentTargetIdentifier(identifier) => {
                let atom = self.owner.atom(identifier.name.as_str());
                self.prepare_assignment_name_settled(atom, settled)
            }
            SimpleAssignmentTarget::StaticMemberExpression(member) => {
                self.static_member_reference(member)
            }
            SimpleAssignmentTarget::PrivateFieldExpression(member) => {
                let atom = self.owner.private_name_atom(member.field.span);
                let object = self.expression(&member.object);
                AssignmentReference::PrivateField { object, atom }
            }
            SimpleAssignmentTarget::ComputedMemberExpression(member) => {
                if matches!(&member.object, Expression::Super(_)) {
                    self.super_index_reference(member)
                } else {
                    self.computed_reference(member)
                }
            }
            _ => self.unsupported_assignment_target(target),
        }
    }

    /// A target that is not assignable: rejected, with a reference to `undefined` in its place.
    fn unsupported_assignment_target(
        &mut self,
        target: &SimpleAssignmentTarget<'_>,
    ) -> AssignmentReference {
        self.owner
            .reject(target.span(), ASSIGNMENT_TARGET_UNSUPPORTED);
        AssignmentReference::Name {
            atom: self.owner.atom("undefined"),
            environment: None,
        }
    }

    /// The reference of a static member `object.name`: a `super` base, a `this` receiver, or an
    /// object read before the field's store.
    fn static_member_reference(
        &mut self,
        member: &StaticMemberExpression<'_>,
    ) -> AssignmentReference {
        let atom = self.owner.atom(member.property.name.as_str());
        if matches!(&member.object, Expression::Super(_)) {
            let base = self.expression(&member.object);
            let receiver = self.load_this_value();
            let key = self.literal(Constant::String(member.property.name.as_str().into()));
            AssignmentReference::SuperField {
                base,
                key,
                receiver,
            }
        } else if matches!(&member.object, Expression::ThisExpression(_)) {
            AssignmentReference::ThisField(atom)
        } else {
            let object = self.expression(&member.object);
            AssignmentReference::Field { object, atom }
        }
    }

    /// The reference of a `super[key]` member: the key is evaluated before the base, which is
    /// retained before its property key is converted (when the reference is consumed).
    fn super_index_reference(
        &mut self,
        member: &ComputedMemberExpression<'_>,
    ) -> AssignmentReference {
        let receiver = self.load_this_value();
        let key = self.expression(&member.expression);
        // Evaluate the key expression before GetSuperBase, but
        // retain the resulting base before ToPropertyKey (which
        // occurs when the reference is consumed).
        let base = self.expression(&member.object);
        AssignmentReference::SuperIndex {
            base,
            key,
            receiver,
        }
    }

    pub(in crate::compile::ast) fn store_assignment_reference(
        &mut self,
        reference: AssignmentReference,
        value: Register,
    ) {
        match reference {
            AssignmentReference::Abrupt(_) => {}
            AssignmentReference::Name { atom, environment } => {
                self.store_name_reference(atom, environment, value)
            }
            AssignmentReference::ThisField(atom) => {
                let site = self.owner.cache_site();
                self.emit_set_this_field(value, site, atom);
            }
            AssignmentReference::Field { object, atom } => {
                let site = self.owner.cache_site();
                self.emit_set_field(value, object, site, atom);
            }
            AssignmentReference::SuperField {
                base,
                key,
                receiver,
            }
            | AssignmentReference::SuperIndex {
                base,
                key,
                receiver,
            } => self.super_set(base, key, value, receiver),
            AssignmentReference::PrivateField { object, atom } => {
                self.check_private_member(object, atom);
                let site = self.owner.cache_site();
                self.emit_set_field(value, object, site, atom);
            }
            AssignmentReference::Index { object, key } => {
                self.emit_set_index(value, object, key, self.strict);
            }
        }
    }

    /// Throws unless the object in `object` has the private member `atom` (`CheckPrivate`).
    fn check_private_member(&mut self, object: Register, atom: Atom) {
        self.emit(
            Op::CheckPrivate,
            object,
            Register::from_raw(0),
            Register::from_raw(0),
            atom.raw(),
        );
    }

    /// Stores into the binding `atom`: through the resolved `environment` when the name resolves
    /// at run time, otherwise as an ordinary name.
    pub(super) fn store_name_reference(
        &mut self,
        atom: Atom,
        environment: Option<Register>,
        value: Register,
    ) {
        match environment {
            Some(environment) => {
                let store = if self.strict {
                    Op::StoreResolvedNameStrict
                } else {
                    Op::StoreResolvedName
                };
                self.emit(store, value, environment, Register::from_raw(0), atom.raw());
            }
            None => self.store_atom(atom, value),
        }
    }

    pub(super) fn prepare_assignment_name(&mut self, atom: Atom) -> AssignmentReference {
        self.prepare_assignment_name_settled(atom, false)
    }

    pub(super) fn prepare_assignment_name_settled(
        &mut self,
        atom: Atom,
        settled: bool,
    ) -> AssignmentReference {
        let capture_global_reference = !settled && self.needs_strict_global_reference_capture(atom);
        // RHS eval can introduce a nearer binding, but PutValue must retain
        // the environment selected by the LHS. Own local slots are stable.
        let capture_eval_reference = self.modes.dynamic_eval
            && !self
                .regs
                .local_slots
                .contains_key(&self.resolve_lexical(atom));
        let resolve_reference =
            self.with_depth != 0 || capture_global_reference || capture_eval_reference;
        let environment = if resolve_reference {
            let resolved = self.reg();
            let cache = self.owner.cache_site();
            self.emit(
                Op::ResolveName,
                resolved,
                Register::from_raw(u16::from(capture_global_reference)),
                Register::from_raw(cache),
                atom.raw(),
            );
            Some(resolved)
        } else {
            None
        };
        AssignmentReference::Name { atom, environment }
    }
}
