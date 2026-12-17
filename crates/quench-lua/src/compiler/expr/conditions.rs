//! Conditions of the compiler's tests and jumps: how an expression decides a branch, as `ConditionCompiler`.

use super::*;

impl ConditionCompiler<Expr> for Compiler {
    fn test_form(value: &Expr) -> Test<'_, Expr> {
        match value {
            Expr::Paren(inner, _) => Test::Inner(inner),
            Expr::Unary {
                op: UnOp::Not,
                expr,
                ..
            } => Test::Not(expr),
            Expr::Binary {
                op: BinOp::And,
                left,
                right,
                ..
            } => Test::And(left, right),
            Expr::Binary {
                op: BinOp::Or,
                left,
                right,
                ..
            } => Test::Or(left, right),
            Expr::Nil(..)
            | Expr::Bool(..)
            | Expr::Int(..)
            | Expr::Float(..)
            | Expr::Str(..)
            | Expr::Vararg(..)
            | Expr::Name(..)
            | Expr::Unary { .. }
            | Expr::Binary { .. }
            | Expr::Table { .. }
            | Expr::Function(..)
            | Expr::Call(..)
            | Expr::Field { .. }
            | Expr::Index { .. } => Test::Leaf,
        }
    }

    fn boolean_leaf(value: &Expr) -> bool {
        matches!(
            value,
            Expr::Binary { op: BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge, .. }
        )
    }

    fn patch_test(&mut self, jump: Pc) {
        let code = &mut self.fn_mut().code;
        code.patch_jump(jump, code.pc());
    }

    fn unconditional_jump(&mut self) -> Pc {
        self.fn_mut().code.jump(Pc::UNPATCHED)
    }

    fn truth_jump(&mut self, value: &Expr, when: bool) -> Pc {
        let saved = self.fn_mut().next_reg;
        let reg = self.compile_expr_to_reg(value);
        self.fn_mut().next_reg = saved;
        let code = &mut self.fn_mut().code;
        // Computed values are temporaries consumed by this jump; a variable's register remains live.
        if matches!(peel_parens(value), Expr::Name(..)) {
            code.jump_if(reg, LUA_TRUTH_FLAG, when, Pc::UNPATCHED)
        } else {
            code.jump_on_temp(reg, LUA_TRUTH_FLAG, when, Pc::UNPATCHED)
        }
    }
}

/// A short-circuit exit carries the selected operand in the destination.
/// Route nested tests before merging values with different truth outcomes.
pub(super) struct Selected<'a> {
    compiler: &'a mut Compiler,
    dst: Register,
}

impl<'a> Selected<'a> {
    pub(super) fn new(compiler: &'a mut Compiler, dst: Register) -> Self {
        Self { compiler, dst }
    }
}

impl ConditionCompiler<Expr> for Selected<'_> {
    fn test_form(value: &Expr) -> Test<'_, Expr> {
        match Compiler::test_form(value) {
            // Negation produces a boolean, so keep the operation itself.
            Test::Not(_) => Test::Leaf,
            form => form,
        }
    }

    fn patch_test(&mut self, jump: Pc) {
        self.compiler.patch_test(jump);
    }

    fn unconditional_jump(&mut self) -> Pc {
        self.compiler.unconditional_jump()
    }

    fn truth_jump(&mut self, value: &Expr, when: bool) -> Pc {
        self.compiler.compile_expr_single(value, self.dst);
        self.compiler.fn_mut().code.jump_if(self.dst, LUA_TRUTH_FLAG, when, Pc::UNPATCHED)
    }
}
