//! Lua 5.4 expression, binary/unary operator, short-circuit, and constant compilation.

use super::Compiler;
use super::scope::{VarLookup, resolve_var};
use crate::ast::{BinOp, Expr, UnOp};
use quench_runtime::bytecode::{
    ImmediateLayout, Op, Operand, Register, UNARY_OP_EXACT_NEG, UNARY_OP_INT64_NOT,
    UNARY_OP_SEQUENCE_LENGTH,
};
use quench_runtime::staged::TruthRule;
use quench_runtime::vm::operations::{
    BINARY_OP_CONCAT, BINARY_OP_EXACT_ADD, BINARY_OP_EXACT_MUL, BINARY_OP_EXACT_SUB,
    BINARY_OP_FLOAT_DIV, BINARY_OP_FLOAT_POW, BINARY_OP_FLOOR_DIVIDE, BINARY_OP_FLOOR_REMAINDER,
    BINARY_OP_INT64_AND, BINARY_OP_INT64_OR, BINARY_OP_INT64_SHL, BINARY_OP_INT64_SHR,
    BINARY_OP_INT64_XOR, BINARY_OP_VALUE_EQUAL, BINARY_OP_VALUE_NOT_EQUAL, binary_operator,
};

const LUA_TRUTH_FLAG: u16 = TruthRule::NullishOrFalse as u16;

impl Compiler {
    pub(super) fn compile_expr_single(&mut self, expr: &Expr, dst: Register) {
        if self.try_compile_literal(expr, dst) {
            return;
        }
        match expr {
            Expr::Vararg(_) => self.compile_vararg_first(dst),
            Expr::Paren(inner, _) => self.compile_expr_single(inner, dst),
            Expr::Name(name, _) => self.compile_load_var(name, dst),
            Expr::Unary { op, expr, .. } => self.compile_unary(*op, expr, dst),
            Expr::Binary { op: BinOp::And, left, right, .. } => {
                self.compile_short_circuit(false, left, right, dst);
            }
            Expr::Binary { op: BinOp::Or, left, right, .. } => {
                self.compile_short_circuit(true, left, right, dst);
            }
            Expr::Binary { op, left, right, .. } => self.compile_binary(*op, left, right, dst),
            other => self.compile_expr_compound(other, dst),
        }
    }

    fn compile_expr_compound(&mut self, expr: &Expr, dst: Register) {
        match expr {
            Expr::Table { fields, .. } => self.compile_table(fields, dst),
            Expr::Function(func) => self.compile_closure(func, dst),
            Expr::Call(call) => self.compile_call_expr(call, dst, false),
            Expr::Field { table, key, .. } => self.compile_get_field(table, key, dst),
            Expr::Index { table, key, .. } => self.compile_get_index(table, key, dst),
            _ => unreachable!("handled by compile_expr_single"),
        }
    }

    fn try_compile_literal(&mut self, expr: &Expr, dst: Register) -> bool {
        let c = match expr {
            Expr::Nil(_) => self.prog.const_undefined(),
            Expr::Bool(b, _) => self.prog.const_bool(*b),
            Expr::Int(i, _) => self.prog.const_exact_int(*i),
            Expr::Float(f, _) => self.prog.const_float(*f),
            Expr::Str(bytes, _) => self.const_lua_bytes(bytes),
            _ => return false,
        };
        self.fn_mut().emit(Op::LoadConst, dst, 0, 0, c);
        true
    }

    pub(super) fn const_lua_bytes(&mut self, bytes: &[u8]) -> u32 {
        if bytes.iter().all(u8::is_ascii) {
            let s = std::str::from_utf8(bytes).expect("verified ascii");
            self.prog.const_str(s)
        } else {
            let units: Vec<u16> = bytes.iter().map(|&b| u16::from(b)).collect();
            self.prog.const_units(units)
        }
    }

    fn compile_vararg_first(&mut self, dst: Register) {
        let Some(slot) = self.fn_mut().rest_slot else {
            let c = self.prog.const_undefined();
            self.fn_mut().emit(Op::LoadConst, dst, 0, 0, c);
            return;
        };
        let saved = self.fn_mut().next_reg;
        let arr = self.fn_mut().alloc_reg();
        let idx = self.fn_mut().alloc_reg();
        self.fn_mut().emit(Op::LoadLocal, arr, 0, 0, u32::from(slot));
        let c0 = self.prog.const_exact_int(0);
        self.fn_mut().emit(Op::LoadConst, idx, 0, 0, c0);
        self.fn_mut().emit(Op::GetIndex, dst, arr, idx, 0);
        self.fn_mut().next_reg = saved;
    }

    pub(super) fn compile_load_var(&mut self, name: &str, dst: Register) {
        let loc = resolve_var(&mut self.fn_stack, self.cur_fn, name, false, &mut self.prog);
        match loc {
            VarLookup::Local { slot, .. } => {
                self.fn_mut().emit(Op::LoadLocal, dst, 0, 0, u32::from(slot));
            }
            VarLookup::Capture { depth, slot, .. } => {
                let imm = ImmediateLayout::capture_immediate(usize::from(depth), slot);
                self.fn_mut().emit(Op::LoadCapture, dst, 0, 0, imm);
            }
            VarLookup::EnvLocal { slot, atom } => {
                let saved = self.fn_mut().next_reg;
                let env_reg = self.fn_mut().alloc_reg();
                let site = self.prog.next_cache_site();
                self.fn_mut().emit(Op::LoadLocal, env_reg, 0, 0, u32::from(slot));
                self.fn_mut().emit(Op::GetField, dst, env_reg, site, atom);
                self.fn_mut().next_reg = saved;
            }
            VarLookup::EnvCapture { depth, slot, atom } => {
                let saved = self.fn_mut().next_reg;
                let env_reg = self.fn_mut().alloc_reg();
                let imm = ImmediateLayout::capture_immediate(usize::from(depth), slot);
                let site = self.prog.next_cache_site();
                self.fn_mut().emit(Op::LoadCapture, env_reg, 0, 0, imm);
                self.fn_mut().emit(Op::GetField, dst, env_reg, site, atom);
                self.fn_mut().next_reg = saved;
            }
        }
    }

    fn compile_unary(&mut self, op: UnOp, expr: &Expr, dst: Register) {
        if let UnOp::Neg = op {
            match expr {
                Expr::Int(v, _) => {
                    let c = self.prog.const_exact_int(v.wrapping_neg());
                    self.fn_mut().emit(Op::LoadConst, dst, 0, 0, c);
                    return;
                }
                Expr::Float(f, _) => {
                    let c = self.prog.const_float(-*f);
                    self.fn_mut().emit(Op::LoadConst, dst, 0, 0, c);
                    return;
                }
                _ => {}
            }
        }
        let saved = self.fn_mut().next_reg;
        let src = self.fn_mut().alloc_reg();
        self.compile_expr_single(expr, src);
        match op {
            UnOp::Not => {
                self.emit_lua_not(src, dst);
            }
            UnOp::Neg => {
                self.fn_mut().emit(Op::Unary, dst, src, 0, UNARY_OP_EXACT_NEG);
            }
            UnOp::Len => {
                self.fn_mut()
                    .emit(Op::Unary, dst, src, 0, UNARY_OP_SEQUENCE_LENGTH);
            }
            UnOp::BitNot => {
                self.fn_mut().emit(Op::Unary, dst, src, 0, UNARY_OP_INT64_NOT);
            }
        }
        self.fn_mut().next_reg = saved;
    }

    fn emit_lua_not(&mut self, src: Register, dst: Register) {
        let j_falsy = self
            .fn_mut()
            .emit(Op::JumpFalse, src, LUA_TRUTH_FLAG, 0, 0);
        let c_false = self.prog.const_bool(false);
        self.fn_mut().emit(Op::LoadConst, dst, 0, 0, c_false);
        let j_end = self.fn_mut().emit(Op::Jump, 0, 0, 0, 0);
        let falsy_pc = self.fn_mut().current_pc();
        self.fn_mut().patch_jump(j_falsy, falsy_pc);
        let c_true = self.prog.const_bool(true);
        self.fn_mut().emit(Op::LoadConst, dst, 0, 0, c_true);
        let end_pc = self.fn_mut().current_pc();
        self.fn_mut().patch_jump(j_end, end_pc);
    }

    fn compile_short_circuit(&mut self, on_true: bool, left: &Expr, right: &Expr, dst: Register) {
        self.compile_expr_single(left, dst);
        let j_op = if on_true { Op::JumpTrue } else { Op::JumpFalse };
        let jump_pc = self.fn_mut().emit(j_op, dst, LUA_TRUTH_FLAG, 0, 0);
        self.compile_expr_single(right, dst);
        let end_pc = self.fn_mut().current_pc();
        self.fn_mut().patch_jump(jump_pc, end_pc);
    }

    fn compile_binary(&mut self, op: BinOp, left: &Expr, right: &Expr, dst: Register) {
        let saved = self.fn_mut().next_reg;
        let l_reg = self.fn_mut().alloc_reg();
        let r_reg = self.fn_mut().alloc_reg();
        self.compile_expr_single(left, l_reg);
        self.compile_expr_single(right, r_reg);
        let (op_code, lhs, rhs) = binary_op_layout(op, l_reg, r_reg);
        self.fn_mut().emit(
            Op::Binary,
            dst,
            Operand::register(lhs).0,
            Operand::register(rhs).0,
            op_code,
        );
        self.fn_mut().next_reg = saved;
    }

    fn compile_get_field(&mut self, table: &Expr, key: &str, dst: Register) {
        let saved = self.fn_mut().next_reg;
        let tbl = self.fn_mut().alloc_reg();
        self.compile_expr_single(table, tbl);
        let atom = self.prog.intern(key);
        let site = self.prog.next_cache_site();
        self.fn_mut().emit(Op::GetField, dst, tbl, site, atom);
        self.fn_mut().next_reg = saved;
    }

    fn compile_get_index(&mut self, table: &Expr, key: &Expr, dst: Register) {
        let saved = self.fn_mut().next_reg;
        let tbl = self.fn_mut().alloc_reg();
        let key_reg = self.fn_mut().alloc_reg();
        self.compile_expr_single(table, tbl);
        self.compile_expr_single(key, key_reg);
        self.fn_mut().emit(Op::GetIndex, dst, tbl, key_reg, 0);
        self.fn_mut().next_reg = saved;
    }

    pub(super) fn emit_jump_false(&mut self, cond: Register, target: u32) -> usize {
        self.fn_mut()
            .emit(Op::JumpFalse, cond, LUA_TRUTH_FLAG, 0, target)
    }

    pub(super) fn emit_jump_true(&mut self, cond: Register, target: u32) -> usize {
        self.fn_mut()
            .emit(Op::JumpTrue, cond, LUA_TRUTH_FLAG, 0, target)
    }
}

const BINARY_OP_LAYOUTS: &[(BinOp, u32)] = &[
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

fn binary_op_layout(op: BinOp, l: Register, r: Register) -> (u32, Register, Register) {
    let code = BINARY_OP_LAYOUTS
        .iter()
        .find(|&&(k, _)| k == op)
        .expect("short-circuit handled before binary_op_layout")
        .1;
    (code, l, r)
}
