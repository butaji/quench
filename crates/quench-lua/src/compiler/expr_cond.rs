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
        self.emit_branch(on_true, left, &mut short_jumps);
        self.compile_expr_single(right, dst);
        let j_end = self.fn_mut().code.jump(0);
        let short_pc = self.fn_mut().code.pc();
        self.patch_all(&short_jumps, short_pc);
        let c_short = self.prog.const_bool(on_true);
        self.fn_mut().code.emit_load_const(dst, c_short);
        let end_pc = self.fn_mut().code.pc();
        self.fn_mut().code.patch_jump(j_end, end_pc);
    }

    pub(super) fn emit_branch(&mut self, on_true: bool, expr: &Expr, jumps: &mut Vec<Pc>) {
        match peel_parens(expr) {
            Expr::Bool(b, _) => {
                if *b == on_true {
                    jumps.push(self.fn_mut().code.jump(0));
                }
            }
            Expr::Nil(_) => {
                if !on_true {
                    jumps.push(self.fn_mut().code.jump(0));
                }
            }
            Expr::Unary { op: UnOp::Not, expr: inner, .. } => {
                self.emit_branch(!on_true, inner, jumps);
            }
            Expr::Binary { op, left, right, .. } => {
                self.emit_binary_branch(on_true, *op, left, right, jumps, expr);
            }
            other => self.emit_value_branch(other, on_true, jumps),
        }
    }

    fn emit_binary_branch(
        &mut self,
        on_true: bool,
        op: BinOp,
        left: &Expr,
        right: &Expr,
        jumps: &mut Vec<Pc>,
        whole: &Expr,
    ) {
        match op {
            BinOp::Or => self.emit_short_branch(on_true, true, left, right, jumps),
            BinOp::And => self.emit_short_branch(on_true, false, left, right, jumps),
            _ if !on_true && comparison_op_code(op).is_some() => {
                jumps.push(self.emit_binary_cmp_jump_false(op, left, right));
            }
            _ if on_true && is_eq_op(op) => {
                jumps.push(self.emit_flipped_eq_jump(op, left, right));
            }
            _ => self.emit_value_branch(whole, on_true, jumps),
        }
    }

    fn emit_short_branch(
        &mut self,
        on_true: bool,
        is_or: bool,
        left: &Expr,
        right: &Expr,
        jumps: &mut Vec<Pc>,
    ) {
        if on_true == is_or {
            self.emit_branch(on_true, left, jumps);
            self.emit_branch(on_true, right, jumps);
        } else {
            let mut skip = Vec::new();
            self.emit_branch(!on_true, left, &mut skip);
            self.emit_branch(on_true, right, jumps);
            let fall = self.fn_mut().code.pc();
            self.patch_all(&skip, fall);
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

    fn emit_binary_cmp_jump_false(&mut self, op: BinOp, left: &Expr, right: &Expr) -> Pc {
        let op_code = comparison_op_code(op).expect("verified comparison operator");
        let saved = self.fn_mut().next_reg;
        let (l_op, r_op) = self.compile_canonical_pair(op, left, right);
        let jump = self.fn_mut().code.jump_unless(op_code, l_op, r_op, 0);
        self.fn_mut().next_reg = saved;
        jump
    }

    fn emit_value_branch(&mut self, expr: &Expr, on_true: bool, jumps: &mut Vec<Pc>) {
        let saved = self.fn_mut().next_reg;
        let r = self.compile_expr_to_reg(expr);
        let jump = if on_true {
            self.emit_jump_true(r, 0)
        } else {
            self.emit_jump_false(r, 0)
        };
        jumps.push(jump);
        self.fn_mut().next_reg = saved;
    }

    pub(super) fn patch_all(&mut self, jumps: &[Pc], target: usize) {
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

pub(super) fn is_eq_op(op: BinOp) -> bool {
    matches!(op, BinOp::Eq | BinOp::Ne)
}

pub(super) fn canonicalize_eq_operands(
    op: BinOp,
    l_op: Operand,
    r_op: Operand,
) -> (Operand, Operand) {
    if is_eq_op(op)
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
