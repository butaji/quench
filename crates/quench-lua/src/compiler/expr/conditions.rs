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
        self.fn_mut().code.jump_if(reg, LUA_TRUTH_FLAG, when, Pc::UNPATCHED)
    }

    fn comparison_exit(&mut self, value: &Expr) -> Option<Pc> {
        let Expr::Binary {
            op, left, right, ..
        } = value
        else {
            return None;
        };
        let Continue(Eager::Comparison(operator)) = binary_form(*op) else {
            return None;
        };
        let saved = self.fn_mut().next_reg;
        let left = self.compile_operand(left);
        let right = self.compile_operand(right);
        self.fn_mut().next_reg = saved;
        Some(self.fn_mut().code.jump_unless(operator, left, right, Pc::UNPATCHED))
    }
}
