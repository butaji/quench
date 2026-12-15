//! Lua 5.4 expression, binary/unary operator, short-circuit, and constant compilation.

use super::Compiler;
use super::scope::{VarLookup, VarStorage, resolve_var};
use crate::ast::{BinOp, Expr, UnOp};
use quench_runtime::bytecode::{ConditionCompiler, Emit as _, Operations as _, Test};
use quench_runtime::bytecode::{
    Atom, ImmediateLayout, Operand, Pc, Register, UNARY_OP_EXACT_NEG, UNARY_OP_INT64_NOT,
    UNARY_OP_SEQUENCE_LENGTH,
};
use quench_runtime::staged::{ArithmeticMode, TruthRule};
use quench_runtime::typed_ir::{IntRange, IntRangeArithmetic};
use quench_runtime::vm::operations::{
    BINARY_OP_CONCAT, BINARY_OP_EXACT_ADD, BINARY_OP_EXACT_MUL, BINARY_OP_EXACT_SUB,
    BINARY_OP_FLOAT_DIV, BINARY_OP_FLOAT_POW, BINARY_OP_FLOOR_DIVIDE, BINARY_OP_FLOOR_REMAINDER,
    BINARY_OP_INT64_AND, BINARY_OP_INT64_OR, BINARY_OP_INT64_SHL, BINARY_OP_INT64_SHR,
    BINARY_OP_INT64_XOR, BINARY_OP_VALUE_EQUAL, BINARY_OP_VALUE_NOT_EQUAL, binary_operator,
    unary_operator,
};

pub(super) const LUA_TRUTH_FLAG: u16 = TruthRule::NullishOrFalse as u16;

pub(super) fn peel_parens(mut expr: &Expr) -> &Expr {
    while let Expr::Paren(inner, _) = expr {
        expr = inner;
    }
    expr
}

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
            Expr::Binary {
                op: BinOp::And,
                left,
                right,
                ..
            } => {
                self.compile_short_circuit(false, left, right, dst);
            }
            Expr::Binary {
                op: BinOp::Or,
                left,
                right,
                ..
            } => {
                self.compile_short_circuit(true, left, right, dst);
            }
            Expr::Binary {
                op, left, right, ..
            } => {
                self.compile_binary(*op, left, right, dst);
            }
            other => self.compile_expr_compound(other, dst),
        }
    }

    pub(super) fn compile_expr_to_reg(&mut self, expr: &Expr) -> Register {
        let expr = peel_parens(expr);
        if let Expr::Name(name, _) = expr
            && let VarLookup::Reg { reg, .. } =
                resolve_var(&mut self.fn_stack, name, &mut self.prog)
        {
            return reg;
        }
        let r = self.fn_mut().alloc_reg();
        self.compile_expr_single(expr, r);
        r
    }

    pub(super) fn compile_operand(&mut self, expr: &Expr) -> Operand {
        let expr = peel_parens(expr);
        if let Some(idx) = self.literal_const_idx(expr) {
            return self.const_operand_or_load(idx);
        }
        Operand::register(self.compile_expr_to_reg(expr))
    }

    pub(super) fn const_operand_or_load(&mut self, const_idx: u32) -> Operand {
        if let Some(op) = Operand::constant(const_idx) {
            return op;
        }
        let r = self.fn_mut().alloc_reg();
        self.fn_mut().code.emit_load_const(r, const_idx);
        Operand::register(r)
    }

    pub(super) fn load_storage_to_reg(&mut self, storage: VarStorage) -> Register {
        match storage {
            VarStorage::Reg(r) => r,
            VarStorage::Slot(slot) => {
                let r = self.fn_mut().alloc_reg();
                self.fn_mut().code.emit_load_local(r, 0, 0, u32::from(slot));
                r
            }
        }
    }

    pub(super) fn move_storage_into(&mut self, dst: Register, storage: VarStorage) {
        match storage {
            VarStorage::Reg(r) if r == dst => {}
            VarStorage::Reg(r) => {
                self.fn_mut().code.emit_move(dst, r);
            }
            VarStorage::Slot(slot) => {
                self.fn_mut()
                    .code
                    .emit_load_local(dst, 0, 0, u32::from(slot));
            }
        }
    }

    pub(super) fn store_reg_to_storage(&mut self, storage: VarStorage, src: Register) {
        match storage {
            VarStorage::Reg(r) if r == src => {}
            VarStorage::Reg(r) => {
                self.fn_mut().code.emit_move(r, src);
            }
            VarStorage::Slot(slot) => {
                self.fn_mut()
                    .code
                    .emit_store_local(src, None, false, u32::from(slot));
            }
        }
    }

    fn compile_expr_compound(&mut self, expr: &Expr, dst: Register) {
        match expr {
            Expr::Table { fields, .. } => self.compile_table(fields, dst),
            Expr::Function(func) => self.compile_closure(func, dst),
            Expr::Call(call) => self.compile_call_expr(call, dst, false),
            Expr::Field { table, key, .. } => self.compile_get_field(table, key, dst),
            Expr::Index { table, key, .. } => self.compile_get_index(table, key, dst),
            Expr::Nil(..)
            | Expr::Bool(..)
            | Expr::Int(..)
            | Expr::Float(..)
            | Expr::Str(..)
            | Expr::Vararg(..)
            | Expr::Name(..)
            | Expr::Paren(..)
            | Expr::Unary { .. }
            | Expr::Binary { .. } => unreachable!("handled by compile_expr_single"),
        }
    }

    fn try_compile_literal(&mut self, expr: &Expr, dst: Register) -> bool {
        let Some(c) = self.literal_const_idx(expr) else {
            return false;
        };
        self.fn_mut().code.emit_load_const(dst, c);
        true
    }

    fn literal_const_idx(&mut self, expr: &Expr) -> Option<u32> {
        Some(match expr {
            Expr::Nil(_) => self.prog.const_undefined(),
            Expr::Bool(b, _) => self.prog.const_bool(*b),
            Expr::Int(i, _) => self.prog.const_exact_int(*i),
            Expr::Float(f, _) => self.prog.const_float(*f),
            Expr::Str(bytes, _) => self.const_lua_bytes(bytes),
            Expr::Vararg(..)
            | Expr::Name(..)
            | Expr::Paren(..)
            | Expr::Unary { .. }
            | Expr::Binary { .. }
            | Expr::Table { .. }
            | Expr::Function(..)
            | Expr::Call(..)
            | Expr::Field { .. }
            | Expr::Index { .. } => return None,
        })
    }

    /// The constant of a string literal. An ASCII one is also an atom: under typed-value keys a string key names the
    /// property of its text (`KeyRule::classify`), so a projection that holds the key Static names that field.
    pub(super) fn const_lua_bytes(&mut self, bytes: &[u8]) -> u32 {
        if bytes.iter().all(u8::is_ascii) {
            let s = std::str::from_utf8(bytes).expect("verified ascii");
            self.prog.intern(s);
            self.prog.const_str(s)
        } else {
            let units: Vec<u16> = bytes.iter().map(|&b| u16::from(b)).collect();
            self.prog.const_units(units)
        }
    }

    fn compile_vararg_first(&mut self, dst: Register) {
        let saved = self.fn_mut().next_reg;
        let idx = self.fn_mut().alloc_reg();
        let c0 = self.prog.const_exact_int(0);
        self.fn_mut().code.emit_load_const(idx, c0);
        self.emit_vararg_element(dst, idx);
        self.fn_mut().next_reg = saved;
    }

    /// Element `index` of the varargs into `dst`: `ArgumentGet` reads the rest slot's value
    /// at the key as `GetIndex` would. A function without varargs has none, so it is `undefined`.
    pub(super) fn emit_vararg_element(&mut self, dst: Register, index: Register) {
        match self.fn_mut().rest_slot {
            Some(slot) => {
                self.fn_mut()
                    .code
                    .emit_argument_get(dst, index, u32::from(slot));
            }
            None => {
                let c = self.prog.const_undefined();
                self.fn_mut().code.emit_load_const(dst, c);
            }
        }
    }

    pub(super) fn compile_load_var(&mut self, name: &str, dst: Register) {
        let loc = resolve_var(&mut self.fn_stack, name, &mut self.prog);
        match loc {
            VarLookup::Reg { reg, .. } => {
                if reg != dst {
                    self.fn_mut().code.emit_move(dst, reg);
                }
            }
            VarLookup::Local { slot, .. } => {
                self.fn_mut()
                    .code
                    .emit_load_local(dst, 0, 0, u32::from(slot));
            }
            VarLookup::Capture { depth, slot, .. } => {
                let imm = ImmediateLayout::capture_immediate(usize::from(depth), slot);
                self.fn_mut().code.emit_load_capture(dst, imm);
            }
            VarLookup::EnvLocal { slot, atom } => {
                self.load_env_field(dst, None, slot, atom);
            }
            VarLookup::EnvCapture { depth, slot, atom } => {
                self.load_env_field(dst, Some(depth), slot, atom);
            }
        }
    }

    fn load_env_field(&mut self, dst: Register, depth: Option<u16>, slot: u16, atom: Atom) {
        let saved = self.fn_mut().next_reg;
        let env_reg = self.fn_mut().alloc_reg();
        let site = self.prog.next_cache_site();
        match depth {
            None => self
                .fn_mut()
                .code
                .emit_load_local(env_reg, 0, 0, u32::from(slot)),
            Some(d) => {
                let imm = ImmediateLayout::capture_immediate(usize::from(d), slot);
                self.fn_mut().code.emit_load_capture(env_reg, imm)
            }
        };
        self.fn_mut().code.get_field(dst, env_reg, site, atom);
        self.fn_mut().next_reg = saved;
    }

    fn compile_unary(&mut self, op: UnOp, expr: &Expr, dst: Register) {
        if let UnOp::Neg = op
            && self.try_fold_neg(expr, dst)
        {
            return;
        }
        let saved = self.fn_mut().next_reg;
        let src = self.compile_expr_to_reg(expr);
        match op {
            UnOp::Not => {
                self.fn_mut().code.emit_unary(
                    dst,
                    src,
                    LUA_TRUTH_FLAG != 0,
                    unary_operator::LogicalNot,
                );
            }
            UnOp::Neg => {
                self.fn_mut()
                    .code
                    .emit_unary(dst, src, false, UNARY_OP_EXACT_NEG);
            }
            UnOp::Len => {
                self.fn_mut()
                    .code
                    .emit_unary(dst, src, false, UNARY_OP_SEQUENCE_LENGTH);
            }
            UnOp::BitNot => {
                self.fn_mut()
                    .code
                    .emit_unary(dst, src, false, UNARY_OP_INT64_NOT);
            }
        }
        self.fn_mut().next_reg = saved;
    }

    fn try_fold_neg(&mut self, expr: &Expr, dst: Register) -> bool {
        let c = match expr {
            Expr::Int(v, _) => self.prog.const_exact_int(v.wrapping_neg()),
            Expr::Float(f, _) => self.prog.const_float(-*f),
            Expr::Nil(..)
            | Expr::Bool(..)
            | Expr::Str(..)
            | Expr::Vararg(..)
            | Expr::Name(..)
            | Expr::Paren(..)
            | Expr::Unary { .. }
            | Expr::Binary { .. }
            | Expr::Table { .. }
            | Expr::Function(..)
            | Expr::Call(..)
            | Expr::Field { .. }
            | Expr::Index { .. } => return false,
        };
        self.fn_mut().code.emit_load_const(dst, c);
        true
    }

    fn compile_short_circuit(&mut self, on_true: bool, left: &Expr, right: &Expr, dst: Register) {
        self.compile_expr_single(left, dst);
        let jump_pc = self.fn_mut().code.jump_if(dst, LUA_TRUTH_FLAG, on_true, Pc::UNPATCHED);
        self.compile_expr_single(right, dst);
        let end_pc = self.fn_mut().code.pc();
        self.fn_mut().code.patch_jump(jump_pc, end_pc);
    }

    /// Carry the range alongside the operand as it is emitted. A register may
    /// name a counter only until the owning loop is popped.
    fn bounded_operand(&mut self, expr: &Expr) -> (Operand, Option<IntRange>) {
        let expr = peel_parens(expr);
        if let Expr::Binary {
            op, left, right, ..
        } = expr
            && !matches!(op, BinOp::And | BinOp::Or)
        {
            let dst = self.fn_mut().alloc_reg();
            let range = self.compile_binary(*op, left, right, dst);
            return (Operand::register(dst), range);
        }
        let operand = self.compile_operand(expr);
        let range = super::loops_num_scan::signed_int_literal(expr)
            .and_then(|n| i32::try_from(n).ok())
            .map(IntRange::singleton)
            .or_else(|| {
                let reg = operand.register_index()?;
                self.fn_mut()
                    .loops
                    .iter()
                    .rev()
                    .filter_map(|frame| frame.counter)
                    .find_map(|(counter, range)| (counter == reg).then_some(range))
            });
        (operand, range)
    }

    fn compile_binary(
        &mut self,
        op: BinOp,
        left: &Expr,
        right: &Expr,
        dst: Register,
    ) -> Option<IntRange> {
        let saved = self.fn_mut().next_reg;
        let (l_op, a) = self.bounded_operand(left);
        let (r_op, b) = self.bounded_operand(right);
        let (code, result) = bounded_operator(binary_op_code(op), a, b);
        self.fn_mut().code.emit_binary(dst, l_op, r_op, code);
        self.fn_mut().next_reg = saved;
        result
    }

    fn compile_get_field(&mut self, table: &Expr, key: &str, dst: Register) {
        let saved = self.fn_mut().next_reg;
        let tbl = self.compile_expr_to_reg(table);
        let atom = self.prog.intern(key);
        let site = self.prog.next_cache_site();
        self.fn_mut().code.get_field(dst, tbl, site, atom);
        self.fn_mut().next_reg = saved;
    }

    fn compile_get_index(&mut self, table: &Expr, key: &Expr, dst: Register) {
        let saved = self.fn_mut().next_reg;
        let tbl = self.compile_expr_to_reg(table);
        let key_reg = self.compile_expr_to_reg(key);
        self.fn_mut()
            .code
            .emit_get_index(dst, Operand::register(tbl).0, Operand::register(key_reg).0);
        self.fn_mut().next_reg = saved;
    }
}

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

fn binary_op_code(op: BinOp) -> u32 {
    BINARY_OP_LAYOUTS
        .iter()
        .find(|&&(k, _)| k == op)
        .expect("short-circuit handled before binary_op_code")
        .1
}

fn comparison_op_code(op: BinOp) -> Option<u32> {
    matches!(
        op,
        BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge
    )
    .then(|| binary_op_code(op))
}

/// Canonical and exact arithmetic agree on int32 inputs with an int32
/// mathematical result, except when a product could create negative zero.
pub(super) fn bounded_operator(
    code: u32,
    left: Option<IntRange>,
    right: Option<IntRange>,
) -> (u32, Option<IntRange>) {
    let Some((op, ArithmeticMode::Exact)) = ArithmeticMode::from_operator(code) else {
        return (code, None);
    };
    let Some((a, b)) = left.zip(right) else {
        return (code, None);
    };
    if IntRange::may_make_negative_zero(op, a, b) {
        return (code, None);
    }
    match IntRange::arithmetic(op, a, b).filter(IntRange::fits_int32) {
        Some(range) => (ArithmeticMode::Canonical.binary_operator(op), Some(range)),
        None => (code, None),
    }
}
