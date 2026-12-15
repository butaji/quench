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
        let operator = comparison_op_code(*op)?;
        let saved = self.fn_mut().next_reg;
        let left = self.compile_operand(left);
        let right = self.compile_operand(right);
        self.fn_mut().next_reg = saved;
        Some(self.fn_mut().code.jump_unless(operator, left, right, Pc::UNPATCHED))
    }
}

pub(super) const BINARY_OP_LAYOUTS: &[(BinOp, u32)] = &[
    (BinOp::Add, BINARY_OP_EXACT_ADD),
    (BinOp::Sub, BINARY_OP_EXACT_SUB),
    (BinOp::Mul, BINARY_OP_EXACT_MUL),
    (BinOp::Div, BINARY_OP_FLOAT_DIV),
    (BinOp::IDiv, BINARY_OP_FLOOR_DIVIDE),
    (BinOp::Mod, BINARY_OP_FLOOR_REMAINDER),
    (BinOp::Pow, BINARY_OP_FLOAT_POW),
    (BinOp::Concat, BINARY_OP_CONCAT),
    (BinOp::Band, BINARY_OP_INT64_AND),
    (BinOp::Bor, BINARY_OP_INT64_OR),
    (BinOp::Bxor, BINARY_OP_INT64_XOR),
    (BinOp::Shl, BINARY_OP_INT64_SHL),
    (BinOp::Shr, BINARY_OP_INT64_SHR),
    (BinOp::Eq, BINARY_OP_VALUE_EQUAL),
    (BinOp::Ne, BINARY_OP_VALUE_NOT_EQUAL),
    (BinOp::Lt, binary_operator::LessThan),
    (BinOp::Le, binary_operator::LessEqualThan),
    (BinOp::Gt, binary_operator::GreaterThan),
    (BinOp::Ge, binary_operator::GreaterEqualThan),
];
