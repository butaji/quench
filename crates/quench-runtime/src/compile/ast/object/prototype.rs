//! Object literals: the prototype of a literal and the `super` references its methods make.

use super::*;

/// Arguments to the `\0quench:object-literal-prototype` helper: the object and its prototype.
const OBJECT_PROTOTYPE_ARGUMENTS: u16 = 2;

impl FunctionCompiler<'_, '_> {
    pub(super) fn is_object_literal_prototype(property: &ObjectProperty<'_>) -> bool {
        property.kind == PropertyKind::Init
            && !property.method
            && !property.computed
            && !property.shorthand
            && Self::static_key(&property.key) == Some("__proto__")
    }

    pub(super) fn object_literal_create(&mut self, object: Register, prototype: Register) {
        let callee = self.load_name("\0quench:object-literal-create");
        let this = self.literal(Constant::Undefined);
        let start = self.regs.next_reg;
        let slot = self.reg();
        self.emit(Op::Move, slot, prototype, Register::from_raw(0), 0);
        self.emit(
            Op::Call,
            object,
            callee,
            this,
            crate::bytecode::ImmediateLayout::call_immediate(start, 1, false, false),
        );
    }

    pub(super) fn object_literal_prototype(&mut self, object: Register, prototype: Register) {
        let callee = self.load_name("\0quench:object-literal-prototype");
        let this = self.literal(Constant::Undefined);
        let start = self.regs.next_reg;
        for argument in [object, prototype] {
            let slot = self.reg();
            self.emit(Op::Move, slot, argument, Register::from_raw(0), 0);
        }
        let result = self.reg();
        self.emit(
            Op::Call,
            result,
            callee,
            this,
            crate::bytecode::ImmediateLayout::call_immediate(
                start,
                OBJECT_PROTOTYPE_ARGUMENTS,
                false,
                false,
            ),
        );
    }

    /// Whether a method or accessor of `value` may read its home object: some `super`
    /// within it, nested functions and classes included, or a direct `eval`, whose code
    /// may name `super`.
    pub(super) fn object_methods_may_reference_super(value: &ObjectExpression<'_>) -> bool {
        use oxc_ast_visit::{Visit, walk};
        struct SuperFinder(bool);
        impl<'a> Visit<'a> for SuperFinder {
            fn visit_super(&mut self, _: &oxc_ast::ast::Super) {
                self.0 = true;
            }
            fn visit_call_expression(&mut self, call: &oxc_ast::ast::CallExpression<'a>) {
                if crate::compile::early::is_direct_eval_call(call) {
                    self.0 = true;
                } else {
                    walk::walk_call_expression(self, call);
                }
            }
        }
        let mut finder = SuperFinder(false);
        for property in &value.properties {
            if let ObjectPropertyKind::ObjectProperty(property) = property
                && (property.method || property.kind != PropertyKind::Init)
            {
                finder.visit_expression(&property.value);
            }
        }
        finder.0
    }
}
