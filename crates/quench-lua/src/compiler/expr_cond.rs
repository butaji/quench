//! Lua 5.4 conditional jump and short-circuit boolean chain compilation.

use super::Compiler;
use super::expr::{LUA_TRUTH_FLAG, binary_op_code, peel_parens};
use crate::ast::{BinOp, Expr, UnOp};
use quench_runtime::bytecode::{Emit as _, Operations as _, Operand, OperandKind, Pc, Register};
use quench_runtime::vm::operations::{BINARY_OP_VALUE_EQUAL, BINARY_OP_VALUE_NOT_EQUAL};

impl Compiler {
    pub(super) fn compile_short_circuit(
        &mut self,
        on_true: bool,
        left: &Expr,
        right: &Expr,
        dst: Register,
    ) {
        if is_bool_expr(left) {
            self.compile_short_circuit_bool(on_true, left, right, dst);
            return;
        }
        self.compile_expr_single(left, dst);
        let jump_pc = self.fn_mut().code.jump_if(dst, LUA_TRUTH_FLAG, on_true, 0);
        self.compile_expr_single(right, dst);
        let end_pc = self.fn_mut().code.pc();
        self.fn_mut().code.patch_jump(jump_pc, end_pc);
    }

    fn compile_short_circuit_bool(
        &mut self,
        on_true: bool,
        left: &Expr,
        right: &Expr,
        dst: Register,
    ) {
        let mut short_jumps = Vec::new();
        if on_true {
            self.emit_jump_if_truthy(left, &mut short_jumps);
        } else {
            self.emit_jump_if_falsy(left, &mut short_jumps);
        }
        self.compile_expr_single(right, dst);
        let j_end = self.fn_mut().code.jump(0);
        let short_pc = self.fn_mut().code.pc();
        self.patch_all(&short_jumps, short_pc);
        let c_short = self.prog.const_bool(on_true);
        self.fn_mut().code.emit_load_const(dst, c_short);
        let end_pc = self.fn_mut().code.pc();
        self.fn_mut().code.patch_jump(j_end, end_pc);
    }

    fn emit_jump_if_truthy(&mut self, expr: &Expr, true_jumps: &mut Vec<Pc>) {
        let expr = peel_parens(expr);
        match expr {
            Expr::Binary {
                op: BinOp::Or,
                left,
                right,
                ..
            } => {
                self.emit_jump_if_truthy(left, true_jumps);
                self.emit_jump_if_truthy(right, true_jumps);
            }
            Expr::Binary {
                op: op @ (BinOp::Eq | BinOp::Ne),
                left,
                right,
                ..
            } => true_jumps.push(self.emit_flipped_eq_jump(*op, left, right)),
            Expr::Unary {
                op: UnOp::Not,
                expr: inner,
                ..
            } => true_jumps.push(self.emit_cond_jump_false(inner, 0)),
            _ => {
                let saved = self.fn_mut().next_reg;
                let r = self.compile_expr_to_reg(expr);
                true_jumps.push(self.emit_jump_true(r, 0));
                self.fn_mut().next_reg = saved;
            }
        }
    }

    fn emit_flipped_eq_jump(&mut self, op: BinOp, left: &Expr, right: &Expr) -> Pc {
        let saved = self.fn_mut().next_reg;
        let (l_op, r_op) = self.compile_canonical_pair(op, left, right);
        let flipped = if op == BinOp::Eq {
            BINARY_OP_VALUE_NOT_EQUAL
        } else {
            BINARY_OP_VALUE_EQUAL
        };
        let pc = self.fn_mut().code.jump_unless(flipped, l_op, r_op, 0);
        self.fn_mut().next_reg = saved;
        pc
    }

    fn emit_jump_if_falsy(&mut self, expr: &Expr, false_jumps: &mut Vec<Pc>) {
        let expr = peel_parens(expr);
        if let Expr::Binary {
            op: BinOp::And,
            left,
            right,
            ..
        } = expr
        {
            self.emit_jump_if_falsy(left, false_jumps);
            self.emit_jump_if_falsy(right, false_jumps);
        } else {
            false_jumps.push(self.emit_cond_jump_false(expr, 0));
        }
    }

    fn patch_all(&mut self, jumps: &[Pc], target: usize) {
        let code = &mut self.fn_mut().code;
        for &j in jumps {
            code.patch_jump(j, target);
        }
    }

    pub(super) fn compile_canonical_pair(
        &mut self,
        op: BinOp,
        left: &Expr,
        right: &Expr,
    ) -> (Operand, Operand) {
        let l_op = self.compile_operand(left);
        let r_op = self.compile_operand(right);
        canonicalize_eq_operands(op, l_op, r_op)
    }

    pub(super) fn emit_cond_jump_false(&mut self, cond: &Expr, target: Pc) -> Pc {
        let cond = peel_parens(cond);
        if let Expr::Binary {
            op, left, right, ..
        } = cond
            && let Some(op_code) = comparison_op_code(*op)
        {
            let saved = self.fn_mut().next_reg;
            let (l_op, r_op) = self.compile_canonical_pair(*op, left, right);
            let j = self.fn_mut().code.jump_unless(op_code, l_op, r_op, target);
            self.fn_mut().next_reg = saved;
            return j;
        }
        let saved = self.fn_mut().next_reg;
        let j = if let Expr::Unary {
            op: UnOp::Not,
            expr,
            ..
        } = cond
        {
            let r = self.compile_expr_to_reg(expr);
            self.emit_jump_true(r, target)
        } else {
            let r = self.compile_expr_to_reg(cond);
            self.emit_jump_false(r, target)
        };
        self.fn_mut().next_reg = saved;
        j
    }

    pub(super) fn emit_jump_false(&mut self, cond: Register, target: Pc) -> Pc {
        self.fn_mut()
            .code
            .jump_if(cond, LUA_TRUTH_FLAG, false, target)
    }

    pub(super) fn emit_jump_true(&mut self, cond: Register, target: Pc) -> Pc {
        self.fn_mut()
            .code
            .jump_if(cond, LUA_TRUTH_FLAG, true, target)
    }
}

pub(super) fn canonicalize_eq_operands(
    op: BinOp,
    l_op: Operand,
    r_op: Operand,
) -> (Operand, Operand) {
    if matches!(op, BinOp::Eq | BinOp::Ne)
        && l_op.kind() == Some(OperandKind::Constant)
        && r_op.kind() == Some(OperandKind::Register)
    {
        (r_op, l_op)
    } else {
        (l_op, r_op)
    }
}

pub(super) fn comparison_op_code(op: BinOp) -> Option<u32> {
    matches!(
        op,
        BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge
    )
    .then(|| binary_op_code(op))
}

fn is_bool_expr(expr: &Expr) -> bool {
    match peel_parens(expr) {
        Expr::Bool(..) | Expr::Unary { op: UnOp::Not, .. } => true,
        Expr::Binary {
            op, left, right, ..
        } => {
            comparison_op_code(*op).is_some()
                || (matches!(op, BinOp::And | BinOp::Or)
                    && is_bool_expr(left)
                    && is_bool_expr(right))
        }
        _ => false,
    }
}
