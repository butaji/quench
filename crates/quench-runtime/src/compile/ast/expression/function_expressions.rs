//! Expression compilation: function expressions.

use super::*;

impl FunctionCompiler<'_, '_> {
    pub(in crate::compile::ast) fn function_expression(
        &mut self,
        value: &oxc_ast::ast::Function<'_>,
    ) -> Register {
        let context = super::super::super::replay::PlainFunctionContext {
            expression: true,
            default_export: false,
            scopes: self.capture_scopes(),
            parent: self.function_id,
            with_depth: self.with_depth,
            inherited_strict: self.strict,
            prototype_unobservable: self.owner.prototype_unobservable.contains(value.span.start),
        };
        let function = self.owner.compile_plain_function(value, context);
        let dst = self.reg();
        self.emit(
            Op::MakeClosure,
            dst,
            Register::from_raw(0),
            Register::from_raw(0),
            function,
        );
        dst
    }

    pub(in crate::compile::ast) fn arrow_function_expression(
        &mut self,
        value: &oxc_ast::ast::ArrowFunctionExpression<'_>,
    ) -> Register {
        let lexical_this_atom = self.this_override.map(|this| {
            let atom = self.hidden_local("\0quench:lexical-this-override");
            self.store_atom(atom, this);
            atom
        });
        let context = super::super::super::replay::ArrowContext {
            scopes: self.capture_scopes(),
            parent: Some(self.function_id),
            super_static: self.supers.static_,
            super_home: self.supers.home,
            super_home_atom: self.supers.home_atom,
            inherited_strict: self.strict,
            enclosure: Enclosure::of(self.kind.in_class_initializer()),
            lexical_this_atom,
            super_call_binds_this: self.supers.call_binds_this,
            with_depth: self.with_depth,
        };
        let function = self.owner.compile_replayable_arrow(value, context);
        let dst = self.reg();
        self.emit(
            Op::MakeClosure,
            dst,
            Register::from_raw(0),
            Register::from_raw(0),
            function,
        );
        dst
    }

    /// The local slot of this function's own `arguments` binding when `object` names it
    /// statically: `arguments`, or its alias (`arguments_alias`), outside `with`, direct
    /// eval and parameter scopes, unshadowed and held in its frame slot.
    pub(super) fn arguments_binding_slot(&mut self, object: &Expression<'_>) -> Option<u16> {
        let Expression::Identifier(identifier) = object else {
            return None;
        };
        let name = identifier.name.as_str();
        if (name != ARGUMENTS && self.modes.arguments_alias.as_deref() != Some(name))
            || self.with_depth != 0
            || self.modes.dynamic_eval
            || self.parameters.context
            || self.parameters.arguments_slot.is_some()
        {
            return None;
        }
        let atom = self.owner.atom(ARGUMENTS);
        if self.resolve_lexical(atom) != atom || self.local_register(atom).is_some() {
            return None;
        }
        self.regs.local_slots.get(&atom).copied()
    }
}
