use super::array_literal::AccumulatedElement;
use super::*;

mod call_arguments;
mod callee_resolution;
mod typeof_and_delete;

impl FunctionCompiler<'_, '_> {
    pub(super) fn with_source_offset<T>(
        &mut self,
        offset: u32,
        emit: impl FnOnce(&mut Self) -> T,
    ) -> T {
        let previous = self
            .current_source_position
            .replace(self.owner.source_offset(offset));
        let result = emit(self);
        self.current_source_position = previous;
        result
    }

    pub(super) fn static_access_source_offset(&self, member: &StaticMemberExpression<'_>) -> u32 {
        if member.optional {
            self.owner
                .source_delimiter(member.object.span().end, member.span.end, '?')
        } else {
            member.property.span.start
        }
    }

    pub(super) fn computed_access_source_offset(
        &self,
        member: &ComputedMemberExpression<'_>,
    ) -> u32 {
        self.owner
            .source_delimiter(member.object.span().end, member.span.end, '[')
    }

    pub(super) fn call_source_offset(&self, call: &CallExpression<'_>) -> u32 {
        crate::compile::source_syntax::call_offset(
            call,
            self.owner.text,
            &self.owner.script.source_comments,
        )
    }

    pub(super) fn throw_invalid_call_assignment(&mut self, call: &Expression<'_>) -> Register {
        if self.strict {
            self.owner
                .reject_syntax(call.span(), "SyntaxError: invalid call assignment target");
            return self.literal(Constant::Undefined);
        }
        self.expression(call);
        let constructor = self.load_name(crate::bytecode::INTRINSIC_REFERENCE_ERROR_BINDING);
        let error = self.reg();
        self.emit(Op::Construct, error, constructor, constructor, 0);
        self.emit(Op::Throw, error, 0, 0, 0);
        self.literal(Constant::Undefined)
    }

    /// Whether this function binds `atom` in its own scope or an active block, so a reference
    /// to it does not reach an outer scope.
    pub(in crate::compile) fn binds_name(&self, atom: Atom) -> bool {
        self.binds_own_name(atom) || self.scopes.contains(atom)
    }

    /// Whether this function itself binds `atom`, apart from the scopes it is nested in.
    pub(in crate::compile) fn binds_own_name(&self, atom: Atom) -> bool {
        self.function_scope.contains(&atom) || self.active_lexical_binding(atom).is_some()
    }

    pub(super) fn logical(
        &mut self,
        value: &LogicalExpression<'_>,
        debug_name: Option<Atom>,
    ) -> Register {
        let dst = self.reg();
        self.logical_into(value, debug_name, dst);
        dst
    }

    /// A logical expression whose value ends in `dst`, allocated by the caller: the left operand
    /// is computed into `dst` and tested there, and the right operand, when it runs, is computed
    /// into `dst` in place of the left.
    fn logical_into(
        &mut self,
        value: &LogicalExpression<'_>,
        debug_name: Option<Atom>,
        dst: Register,
    ) {
        if value.operator.is_coalesce() {
            return self.coalesce_into(value, debug_name, dst);
        }
        self.expression_into_named(&value.left, debug_name, dst);
        let jump = self.emit(Op::JumpFalse, dst, 0, 0, 0);
        // Past the jump only `dst` and registers allocated before the expression are live,
        // so the right operand reuses the left's temporaries.
        let after_result = self.next_reg;
        if value.operator.is_or() {
            let skip = self.emit(Op::Jump, 0, 0, 0, 0);
            self.patch(jump);
            self.reuse_temporaries_from(dst, |this| {
                this.expression_into_named(&value.right, debug_name, dst)
            });
            self.patch(skip);
        } else {
            self.reuse_temporaries_from(dst, |this| {
                this.expression_into_named(&value.right, debug_name, dst)
            });
            self.patch(jump);
        }
        self.next_reg = after_result;
    }

    pub(super) fn conditional(
        &mut self,
        value: &ConditionalExpression<'_>,
        debug_name: Option<Atom>,
    ) -> Register {
        let dst = self.reg();
        let after_result = self.next_reg;
        let test = self.expression(&value.test);
        let other = self.emit(Op::JumpFalse, test, 0, 0, 0);
        // Past the test's jump only `dst` and registers allocated before the expression are
        // live, and the two arms never both run: each reuses the test's temporaries and computes
        // its value straight into `dst`.
        self.reuse_temporaries_from(dst, |this| {
            this.expression_into_named(&value.consequent, debug_name, dst)
        });
        let end = self.emit(Op::Jump, 0, 0, 0, 0);
        self.patch(other);
        self.reuse_temporaries_from(dst, |this| {
            this.expression_into_named(&value.alternate, debug_name, dst)
        });
        self.patch(end);
        self.next_reg = after_result;
        dst
    }

    /// `conditional` computed into `dst`, a register the caller holds, which may be a local the
    /// arms read: each arm writes `dst` only as its last step (`expression_into_named`), so the
    /// local keeps its value until the arm that runs completes, and no copy follows.
    pub(in crate::compile) fn conditional_into(
        &mut self,
        value: &ConditionalExpression<'_>,
        debug_name: Option<Atom>,
        dst: Register,
    ) {
        let temporaries = self.next_reg;
        let test = self.expression(&value.test);
        let other = self.emit(Op::JumpFalse, test, 0, 0, 0);
        self.next_reg = temporaries;
        self.expression_into_named(&value.consequent, debug_name, dst);
        let end = self.emit(Op::Jump, 0, 0, 0, 0);
        self.patch(other);
        self.next_reg = temporaries;
        self.expression_into_named(&value.alternate, debug_name, dst);
        self.patch(end);
        self.next_reg = temporaries;
    }

    pub(super) fn call(&mut self, value: &CallExpression<'_>) -> Register {
        self.owner.note_invoked_callee(&value.callee);
        if Self::has_spread(&value.arguments) {
            if super::super::early::is_direct_eval_call(value) {
                return self.direct_eval_spread_call(value);
            }
            if matches!(&value.callee, Expression::Super(_)) {
                return self.spread_super_call(value);
            }
            let (callee, this) = self.callee(&value.callee);
            let result = self.spread_call(callee, this, &value.arguments);
            return result;
        }
        let (callee, this) = self.callee(&value.callee);
        let regexp_callee = Self::regexp_argument_call(value).then_some(callee);
        let (base, count) = self.arguments_with_regexp_callee(&value.arguments, regexp_callee);
        let dst = self.reg();
        let direct_eval = super::super::early::is_direct_eval_call(value);
        if direct_eval
            && self.parameter_context
            && value.arguments.first().is_some_and(|argument| {
                matches!(argument, Argument::StringLiteral(literal) if literal.value.contains("var arguments"))
            })
        {
            self.parameter_eval_arguments_error = true;
        }
        let this = if direct_eval {
            self.this_override.unwrap_or(this)
        } else {
            this
        };
        if matches!(&value.callee, Expression::Super(_)) {
            self.emit(
                Op::Construct,
                dst,
                callee,
                base,
                crate::bytecode::ImmediateLayout::construct_immediate(count, true, false),
            );
            self.after_super_call(dst);
        } else {
            let op = if self.forwards_arguments(value) {
                Op::CallForwardingArguments
            } else {
                Op::Call
            };
            let pc = self.emit(
                op,
                dst,
                callee,
                this,
                crate::bytecode::ImmediateLayout::call_immediate(
                    base,
                    count,
                    direct_eval,
                    direct_eval && self.parameter_context,
                ),
            );
            if direct_eval {
                self.record_lexical_binding_site(pc);
            }
        }
        dst
    }

    /// `super(...args)`: the superclass constructs with the spread arguments as one list.
    fn spread_super_call(&mut self, value: &CallExpression<'_>) -> Register {
        let superclass = self.super_constructor();
        let arguments = self.spread_arguments(&value.arguments);
        let result = self.reg();
        self.emit(
            Op::Construct,
            result,
            superclass,
            arguments,
            crate::bytecode::ImmediateLayout::construct_immediate(1, true, true),
        );
        self.after_super_call(result);
        result
    }

    fn lexical_binding_projection(
        &self,
        binding: &LexicalBinding,
    ) -> Option<crate::bytecode::EvalBinding> {
        let slot = *self.local_slots.get(&binding.target)?;
        let scope = &self.lexical_scopes[binding.scope as usize];
        Some(crate::bytecode::EvalBinding {
            atom: binding.source,
            location: crate::bytecode::EvalBindingLocation::Local(slot),
            with_depth: scope.with_depth.saturating_sub(self.inherited_with_depth),
            kind: binding.kind,
            declaration: if scope.catch_parameter {
                crate::bytecode::EvalBindingDeclaration::CatchParameter
            } else {
                crate::bytecode::EvalBindingDeclaration::Lexical
            },
        })
    }

    pub(super) fn record_name_binding_site(&mut self, pc: usize, atom: Atom) {
        let binding = self
            .lexical_bindings_of(atom)
            .find_map(|binding| self.lexical_binding_projection(binding));
        if let Some(binding) = binding {
            self.binding_sites.push(crate::bytecode::BindingSite {
                resume_pc: (pc + 1) as u32,
                bindings: vec![binding],
            });
        }
    }

    pub(super) fn record_lexical_binding_site(&mut self, pc: usize) {
        let mut visible = rustc_hash::FxHashSet::default();
        let mut bindings = Vec::new();
        let mut private_labels = FxHashSet::default();
        for scope in (0..self.lexical_scopes.len()).rev() {
            for binding in self.scope_bindings(scope) {
                let atom = binding.source;
                if binding.kind == LexicalBindingKind::PrivateName
                    && let Some(label) =
                        crate::bytecode::private_identity_label(&self.owner.atoms[atom as usize])
                    && !private_labels.insert(label)
                {
                    continue;
                }
                if binding.kind != LexicalBindingKind::FunctionName
                    && visible.insert(atom)
                    && let Some(binding) = self.lexical_binding_projection(binding)
                {
                    bindings.push(binding);
                }
            }
        }
        crate::bytecode::EvalBinding::sort_by_atom(&mut bindings);
        self.binding_sites.push(crate::bytecode::BindingSite {
            resume_pc: (pc + 1) as u32,
            bindings,
        });
    }

    /// The bindings a dynamic name lookup in this function resolves statically: its function-name
    /// bindings, then the captured bindings its own declarations do not hide.
    pub(crate) fn name_bindings(&mut self) -> crate::bytecode::NameBindings {
        let mut direct = self.function_name_bindings();
        self.push_super_home_binding(&mut direct);
        crate::bytecode::EvalBinding::sort_by_atom(&mut direct);
        // The captured and hidden names are consulted only by lookups through dynamic name
        // resolution, which the whole program decides; `Compiler::finish` resolves them for
        // the functions that may see such a lookup (`capture_layout::dynamic_name_scopes`).
        self.owner.names.deferred_name_bindings.insert(
            self.function_id,
            super::super::DeferredNameBindings {
                names_private_members: self.owner.private_name_references
                    != self.private_name_references,
                direct: direct.clone(),
                scopes: self.scopes.clone(),
                function_scope: self.function_scope.iter().copied().collect(),
            },
        );
        crate::bytecode::NameBindings::new(direct, Vec::new(), None)
    }

    /// The innermost slotted function-name binding of each name, innermost scope first.
    fn function_name_bindings(&self) -> Vec<crate::bytecode::EvalBinding> {
        let mut direct = Vec::new();
        for scope in (0..self.lexical_scopes.len()).rev() {
            let with_depth = self.lexical_scopes[scope].with_depth;
            for binding in self.scope_bindings(scope) {
                let atom = binding.source;
                if binding.kind == LexicalBindingKind::FunctionName
                    && !direct
                        .iter()
                        .any(|binding: &crate::bytecode::EvalBinding| binding.atom == atom)
                    && let Some(slot) = self.local_slots.get(&binding.target)
                {
                    direct.push(crate::bytecode::EvalBinding {
                        atom,
                        location: crate::bytecode::EvalBindingLocation::Local(*slot),
                        with_depth: with_depth.saturating_sub(self.inherited_with_depth),
                        kind: LexicalBindingKind::FunctionName,
                        declaration: crate::bytecode::EvalBindingDeclaration::Lexical,
                    });
                }
            }
        }
        direct
    }

    /// The class home of a direct eval's `super` access, as a direct binding when it resolves:
    /// eval may mention private names only in its string, so its class home still needs the
    /// same lexical capture that compiled super access uses.
    fn push_super_home_binding(&mut self, direct: &mut Vec<crate::bytecode::EvalBinding>) {
        if self.dynamic_eval
            && let Some(atom) = self.super_home_atom
        {
            let location = self
                .local_slots
                .get(&atom)
                .copied()
                .map(crate::bytecode::EvalBindingLocation::Local)
                .or_else(|| {
                    let (depth, slot) = self.scopes.find(atom)?;
                    let depth = u16::try_from(depth).ok()?;
                    Some(crate::bytecode::EvalBindingLocation::Capture { depth, slot })
                });
            if let Some(location) = location
                && !direct.iter().any(|binding| binding.atom == atom)
            {
                direct.push(crate::bytecode::EvalBinding {
                    atom,
                    location,
                    with_depth: 0,
                    kind: LexicalBindingKind::Mutable,
                    declaration: crate::bytecode::EvalBindingDeclaration::Variable,
                });
            }
        }
    }

    fn after_super_call(&mut self, result: Register) {
        self.emit(Op::SuperCallCheck, 0, 0, 0, 0);
        if self.super_call_binds_this {
            self.emit(Op::InitializeThis, result, 0, 0, 0);
        }
    }

    pub(super) fn super_constructor(&mut self) -> Register {
        let active = self.load_name("\0quench:super");
        let get_prototype = self.load_name(crate::bytecode::SUPER_BASE_BINDING);
        let receiver = self.literal(Constant::Undefined);
        let argument = self.reg();
        self.emit(Op::Move, argument, active, 0, 0);
        let result = self.reg();
        self.emit(
            Op::Call,
            result,
            get_prototype,
            receiver,
            crate::bytecode::ImmediateLayout::call_immediate(argument, 1, false, false),
        );
        result
    }

    pub(super) fn construct(&mut self, value: &NewExpression<'_>) -> Register {
        let callee = self.expression(&value.callee);
        if Self::has_spread(&value.arguments) {
            let arguments = self.spread_arguments(&value.arguments);
            let dst = self.reg();
            self.emit(
                Op::Construct,
                dst,
                callee,
                arguments,
                crate::bytecode::ImmediateLayout::construct_immediate(1, false, true),
            );
            return dst;
        }
        let (base, count) = self.arguments(&value.arguments);
        let dst = self.reg();
        self.emit(Op::Construct, dst, callee, base, u32::from(count));
        dst
    }
}
