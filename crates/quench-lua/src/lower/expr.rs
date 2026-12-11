//! Expression lowering for Lua AST nodes onto `FunctionBuilder`.

use super::{lua_bytes_to_string, FnCx, ZERO};
use crate::ast::{BinOp, Expr, UnOp};
use quench_runtime::{IrBinOp, IrConst, IrUnOp, Reg};

impl<'a, 'p, 'b> FnCx<'a, 'p, 'b> {
    /// Evaluates `expr` into a freshly allocated temporary register.
    pub(super) fn eval_expr(&mut self, expr: &'a Expr) -> Reg {
        let reg = self.fb.alloc_reg();
        self.expr_into(expr, reg);
        reg
    }

    /// Evaluates `expr`, storing its single value result into `dst`.
    pub(super) fn expr_into(&mut self, expr: &'a Expr, dst: Reg) {
        match expr {
            Expr::Nil => self.fb.mov(dst, self.undef_reg),
            Expr::True => self.fb.load_const(dst, IrConst::Bool(true)),
            Expr::False => self.fb.load_const(dst, IrConst::Bool(false)),
            Expr::Num(n) => self.fb.load_const(dst, IrConst::Number(*n)),
            Expr::Str(bytes) => self.fb.load_const(dst, IrConst::Str(lua_bytes_to_string(bytes))),
            _ => self.expr_non_literal_into(expr, dst),
        }
    }

    fn expr_non_literal_into(&mut self, expr: &'a Expr, dst: Reg) {
        match expr {
            Expr::Vararg => self.load_first_vararg(dst),
            Expr::Function(func) => self.emit_closure(func, None, dst),
            Expr::Local(var) => self.load_var(var, dst),
            Expr::Global(name) => self.fb.load_global(dst, name),
            Expr::Paren(inner) => self.expr_into(inner, dst),
            _ => self.expr_compound_into(expr, dst),
        }
    }

    fn expr_compound_into(&mut self, expr: &'a Expr, dst: Reg) {
        match expr {
            Expr::Index(obj, key) => self.lower_index_get(obj, key, dst),
            Expr::Call(callee, args) => self.lower_call(callee, args, dst),
            Expr::Method(obj, method, args) => self.lower_method_call(obj, method, args, dst),
            Expr::Binary(op, lhs, rhs) => self.lower_binary(*op, lhs, rhs, dst),
            Expr::Unary(op, inner) => self.lower_unary(*op, inner, dst),
            Expr::Table(fields) => self.lower_table(fields, dst),
            _ => unreachable!("non-compound expr handled earlier"),
        }
    }

    fn load_first_vararg(&mut self, dst: Reg) {
        let Some(va) = self.vararg_local else {
            self.fb.mov(dst, self.undef_reg);
            return;
        };
        let mark = self.fb.reg_mark();
        let arr = self.fb.alloc_reg();
        let idx = self.fb.alloc_reg();
        self.fb.load_local(arr, va);
        self.fb.load_const(idx, IrConst::Number(ZERO));
        self.fb.get_index(dst, arr, idx);
        self.fb.free_regs_to(mark);
    }

    /// Emits a branch jumping to `target` when `expr` is Lua-falsy (`nil` or `false`).
    pub(super) fn branch_if_false(&mut self, expr: &'a Expr, target: quench_runtime::Label) {
        match strip_parens(expr) {
            Expr::Nil | Expr::False => self.fb.jump(target),
            Expr::True | Expr::Num(_) | Expr::Str(_) | Expr::Function(_) | Expr::Table(_) => {}
            Expr::Unary(UnOp::Not, inner) => self.branch_if_true(inner, target),
            Expr::Binary(BinOp::And, lhs, rhs) => {
                self.branch_if_false(lhs, target);
                self.branch_if_false(rhs, target);
            }
            Expr::Binary(BinOp::Or, lhs, rhs) => {
                let pass = self.fb.new_label();
                self.branch_if_true(lhs, pass);
                self.branch_if_false(rhs, target);
                self.fb.bind_label(pass);
            }
            Expr::Binary(op, lhs, rhs) if comparison_op(*op).is_some() => {
                self.branch_compare_false(comparison_op(*op).expect("checked"), lhs, rhs, target);
            }
            _ => self.branch_value_is_falsy(expr, target),
        }
    }

    /// Emits a branch jumping to `target` when `expr` is Lua-truthy (not `nil` and not `false`).
    pub(super) fn branch_if_true(&mut self, expr: &'a Expr, target: quench_runtime::Label) {
        match strip_parens(expr) {
            Expr::True | Expr::Num(_) | Expr::Str(_) | Expr::Function(_) | Expr::Table(_) => {
                self.fb.jump(target);
            }
            Expr::Nil | Expr::False => {}
            Expr::Unary(UnOp::Not, inner) => self.branch_if_false(inner, target),
            Expr::Binary(BinOp::Or, lhs, rhs) => {
                self.branch_if_true(lhs, target);
                self.branch_if_true(rhs, target);
            }
            Expr::Binary(BinOp::And, lhs, rhs) => {
                let skip = self.fb.new_label();
                self.branch_if_false(lhs, skip);
                self.branch_if_true(rhs, target);
                self.fb.bind_label(skip);
            }
            _ => {
                let skip = self.fb.new_label();
                self.branch_if_false(expr, skip);
                self.fb.jump(target);
                self.fb.bind_label(skip);
            }
        }
    }

    fn branch_compare_false(
        &mut self,
        op: IrBinOp,
        lhs: &'a Expr,
        rhs: &'a Expr,
        target: quench_runtime::Label,
    ) {
        let mark = self.fb.reg_mark();
        let l = self.eval_expr(lhs);
        let r = self.eval_expr(rhs);
        self.fb.jump_compare_false(op, l, r, target);
        self.fb.free_regs_to(mark);
    }

    fn branch_value_is_falsy(&mut self, expr: &'a Expr, target: quench_runtime::Label) {
        let mark = self.fb.reg_mark();
        let val = self.eval_expr(expr);
        let f = self.fb.alloc_reg();
        self.fb.load_const(f, IrConst::Bool(false));
        self.fb.jump_compare_false(IrBinOp::StrictNe, val, self.undef_reg, target);
        self.fb.jump_compare_false(IrBinOp::StrictNe, val, f, target);
        self.fb.free_regs_to(mark);
    }

    fn lower_binary(&mut self, op: BinOp, lhs: &'a Expr, rhs: &'a Expr, dst: Reg) {
        match op {
            BinOp::And => self.lower_logical(lhs, rhs, true, dst),
            BinOp::Or => self.lower_logical(lhs, rhs, false, dst),
            BinOp::Concat => self.lower_concat(lhs, rhs, dst),
            BinOp::Mod => self.lower_modulo(lhs, rhs, dst),
            BinOp::IDiv => self.lower_idiv(lhs, rhs, dst),
            _ => self.lower_direct_binop(direct_binop(op), lhs, rhs, dst),
        }
    }

    fn lower_direct_binop(&mut self, op: IrBinOp, lhs: &'a Expr, rhs: &'a Expr, dst: Reg) {
        let mark = self.fb.reg_mark();
        let l = self.eval_expr(lhs);
        let r = self.eval_expr(rhs);
        self.fb.binary(dst, op, l, r);
        self.fb.free_regs_to(mark);
    }

    fn lower_logical(&mut self, lhs: &'a Expr, rhs: &'a Expr, is_and: bool, dst: Reg) {
        let done = self.fb.new_label();
        self.expr_into(lhs, dst);
        let mark = self.fb.reg_mark();
        let f = self.fb.alloc_reg();
        self.fb.load_const(f, IrConst::Bool(false));
        if is_and {
            self.fb.jump_compare_false(IrBinOp::StrictNe, dst, self.undef_reg, done);
            self.fb.jump_compare_false(IrBinOp::StrictNe, dst, f, done);
        } else {
            let eval_rhs = self.fb.new_label();
            self.fb.jump_compare_false(IrBinOp::StrictNe, dst, self.undef_reg, eval_rhs);
            self.fb.jump_compare_false(IrBinOp::StrictNe, dst, f, eval_rhs);
            self.fb.jump(done);
            self.fb.bind_label(eval_rhs);
        }
        self.fb.free_regs_to(mark);
        self.expr_into(rhs, dst);
        self.fb.bind_label(done);
    }

    fn lower_modulo(&mut self, lhs: &'a Expr, rhs: &'a Expr, dst: Reg) {
        let mark = self.fb.reg_mark();
        let l = self.eval_expr(lhs);
        let r = self.eval_expr(rhs);
        self.emit_lua_modulo(l, r, lhs, rhs, dst);
        self.fb.free_regs_to(mark);
    }

    fn emit_lua_modulo(&mut self, l: Reg, r: Reg, lhs: &Expr, rhs: &Expr, dst: Reg) {
        self.fb.binary(dst, IrBinOp::Rem, l, r);
        if self.facts.is_non_negative(lhs)
            && (positive_const(rhs).is_some() || self.facts.is_non_negative(rhs))
        {
            return;
        }
        let zero = self.fb.alloc_reg();
        self.fb.load_const(zero, IrConst::Number(ZERO));
        if positive_const(rhs).is_some() {
            let done = self.fb.new_label();
            self.fb.jump_compare_false(IrBinOp::Lt, dst, zero, done);
            self.fb.binary(dst, IrBinOp::Add, dst, r);
            self.fb.bind_label(done);
            return;
        }
        let rem_nonneg = self.fb.new_label();
        let done = self.fb.new_label();
        self.fb.jump_compare_false(IrBinOp::StrictNe, dst, zero, done);
        self.fb.jump_compare_false(IrBinOp::Lt, dst, zero, rem_nonneg);
        self.fb.jump_compare_false(IrBinOp::Gt, r, zero, done);
        self.fb.binary(dst, IrBinOp::Add, dst, r);
        self.fb.jump(done);
        self.fb.bind_label(rem_nonneg);
        self.fb.jump_compare_false(IrBinOp::Lt, r, zero, done);
        self.fb.binary(dst, IrBinOp::Add, dst, r);
        self.fb.bind_label(done);
    }

    fn lower_idiv(&mut self, lhs: &'a Expr, rhs: &'a Expr, dst: Reg) {
        let mark = self.fb.reg_mark();
        let l = self.eval_expr(lhs);
        let r = self.eval_expr(rhs);
        if nonzero_const(rhs).is_some() {
            let rem = self.fb.alloc_reg();
            self.emit_lua_modulo(l, r, lhs, rhs, rem);
            let diff = self.fb.alloc_reg();
            self.fb.binary(diff, IrBinOp::Sub, l, rem);
            self.fb.binary(dst, IrBinOp::Div, diff, r);
        } else {
            self.call_helper("$lua_idiv", &[l, r], dst);
        }
        self.fb.free_regs_to(mark);
    }

    fn lower_concat(&mut self, lhs: &'a Expr, rhs: &'a Expr, dst: Reg) {
        let mut parts = Vec::new();
        collect_concat_parts(lhs, &mut parts);
        collect_concat_parts(rhs, &mut parts);
        let mark = self.fb.reg_mark();
        let base = self.fb.alloc_reg_window(parts.len() as u16);
        for (idx, part) in parts.iter().enumerate() {
            self.expr_into(part, base + idx as Reg);
        }
        self.fb.string_concat(dst, base, parts.len() as u16);
        self.fb.free_regs_to(mark);
    }

    fn lower_unary(&mut self, op: UnOp, inner: &'a Expr, dst: Reg) {
        match op {
            UnOp::Not => self.lower_lua_not(inner, dst),
            UnOp::Len => {
                let mark = self.fb.reg_mark();
                let arg = self.eval_expr(inner);
                self.call_helper("$len", &[arg], dst);
                self.fb.free_regs_to(mark);
            }
            UnOp::Neg | UnOp::BNot => {
                let mark = self.fb.reg_mark();
                let src = self.eval_expr(inner);
                let ir_op = if op == UnOp::Neg { IrUnOp::Neg } else { IrUnOp::BitNot };
                self.fb.unary(dst, ir_op, src);
                self.fb.free_regs_to(mark);
            }
        }
    }

    fn lower_lua_not(&mut self, inner: &'a Expr, dst: Reg) {
        let is_false_lbl = self.fb.new_label();
        let done = self.fb.new_label();
        self.branch_if_false(inner, is_false_lbl);
        self.fb.load_const(dst, IrConst::Bool(false));
        self.fb.jump(done);
        self.fb.bind_label(is_false_lbl);
        self.fb.load_const(dst, IrConst::Bool(true));
        self.fb.bind_label(done);
    }

    pub(super) fn lower_call(&mut self, callee_expr: &'a Expr, args: &'a [Expr], dst: Reg) {
        let mark = self.fb.reg_mark();
        let callee = self.eval_expr(callee_expr);
        if self.facts.multi_possible && args.last().is_some_and(Expr::is_multi) {
            self.lower_multi_arg_call(callee, self.undef_reg, args, dst);
            self.fb.free_regs_to(mark);
            return;
        }
        let argc = args.len() as u16;
        let args_base = self.fb.alloc_reg_window(argc);
        for (idx, arg) in args.iter().enumerate() {
            self.expr_into(arg, args_base + idx as Reg);
        }
        self.fb.call(dst, callee, self.undef_reg, args_base, argc);
        self.fb.free_regs_to(mark);
    }

    pub(super) fn lower_method_call(
        &mut self,
        obj_expr: &'a Expr,
        method: &str,
        args: &'a [Expr],
        dst: Reg,
    ) {
        let mark = self.fb.reg_mark();
        let argc = (args.len() + 1) as u16;
        let args_base = self.fb.alloc_reg_window(argc);
        self.expr_into(obj_expr, args_base);
        let callee = self.fb.alloc_reg();
        self.fb.get_field(callee, args_base, method);
        if self.facts.multi_possible && args.last().is_some_and(Expr::is_multi) {
            self.lower_multi_arg_call(callee, args_base, args, dst);
            self.fb.free_regs_to(mark);
            return;
        }
        for (idx, arg) in args.iter().enumerate() {
            self.expr_into(arg, args_base + 1 + idx as Reg);
        }
        self.fb.call(dst, callee, self.undef_reg, args_base, argc);
        self.fb.free_regs_to(mark);
    }

    fn lower_multi_arg_call(
        &mut self,
        callee: Reg,
        self_arg: Reg,
        args: &'a [Expr],
        dst: Reg,
    ) {
        let mark = self.fb.reg_mark();
        let has_self = usize::from(self_arg != self.undef_reg);
        let total = 1 + has_self + args.len();
        let base = self.fb.alloc_reg_window(total as u16);
        self.fb.mov(base, callee);
        if has_self == 1 {
            self.fb.mov(base + 1, self_arg);
        }
        let prefix = args.len() - 1;
        for (idx, arg) in args[..prefix].iter().enumerate() {
            self.expr_into(arg, base + (1 + has_self + idx) as Reg);
        }
        self.call_helper_unit("$mclear");
        self.multi_expr_into(&args[prefix], base + (1 + has_self + prefix) as Reg);
        let helper = self.fb.alloc_reg();
        self.fb.load_global(helper, "$mcall");
        self.fb.call(dst, helper, self.undef_reg, base, total as u16);
        self.fb.free_regs_to(mark);
    }

    /// Evaluates `expr` preserving extra return values (expanding `...` via `$vret`).
    pub(super) fn eval_multi_expr(&mut self, expr: &'a Expr) -> Reg {
        let dst = self.fb.alloc_reg();
        self.multi_expr_into(expr, dst);
        dst
    }

    /// Evaluates `expr` into `dst` while also populating Lua's multi-return slots when `expr` is `...`.
    pub(super) fn multi_expr_into(&mut self, expr: &'a Expr, dst: Reg) {
        if matches!(strip_parens(expr), Expr::Vararg) {
            if let Some(va) = self.vararg_local {
                let mark = self.fb.reg_mark();
                let arr = self.fb.alloc_reg();
                self.fb.load_local(arr, va);
                self.call_helper("$vret", &[arr], dst);
                self.fb.free_regs_to(mark);
            } else {
                self.fb.mov(dst, self.undef_reg);
            }
            return;
        }
        self.expr_into(expr, dst);
    }

    /// Calls a registered global runtime helper with register slice `args`.
    pub(super) fn call_helper(&mut self, name: &str, args: &[Reg], dst: Reg) {
        let mark = self.fb.reg_mark();
        let helper = self.fb.alloc_reg();
        let base = self.fb.alloc_reg_window(args.len() as u16);
        for (idx, &arg) in args.iter().enumerate() {
            self.fb.mov(base + idx as Reg, arg);
        }
        self.fb.load_global(helper, name);
        self.fb.call(dst, helper, self.undef_reg, base, args.len() as u16);
        self.fb.free_regs_to(mark);
    }

    /// Calls a zero-argument global helper discarding its result.
    pub(super) fn call_helper_unit(&mut self, name: &str) {
        let mark = self.fb.reg_mark();
        let helper = self.fb.alloc_reg();
        let dst = self.fb.alloc_reg();
        self.fb.load_global(helper, name);
        self.fb.call(dst, helper, self.undef_reg, mark, 0);
        self.fb.free_regs_to(mark);
    }
}

fn collect_concat_parts<'a>(expr: &'a Expr, out: &mut Vec<&'a Expr>) {
    match strip_parens(expr) {
        Expr::Binary(BinOp::Concat, l, r) => {
            collect_concat_parts(l, out);
            collect_concat_parts(r, out);
        }
        other => out.push(other),
    }
}

pub(super) fn strip_parens(mut expr: &Expr) -> &Expr {
    while let Expr::Paren(inner) = expr {
        expr = inner;
    }
    expr
}

const COMPARE_BIN_OPS: [(BinOp, IrBinOp); 6] = [
    (BinOp::Eq, IrBinOp::StrictEq),
    (BinOp::Ne, IrBinOp::StrictNe),
    (BinOp::Lt, IrBinOp::Lt),
    (BinOp::Le, IrBinOp::Le),
    (BinOp::Gt, IrBinOp::Gt),
    (BinOp::Ge, IrBinOp::Ge),
];

fn comparison_op(op: BinOp) -> Option<IrBinOp> {
    COMPARE_BIN_OPS
        .iter()
        .find(|(b, _)| *b == op)
        .map(|(_, ir)| *ir)
}

const DIRECT_BIN_OPS: [(BinOp, IrBinOp); 16] = [
    (BinOp::Add, IrBinOp::Add),
    (BinOp::Sub, IrBinOp::Sub),
    (BinOp::Mul, IrBinOp::Mul),
    (BinOp::Div, IrBinOp::Div),
    (BinOp::Pow, IrBinOp::Pow),
    (BinOp::Eq, IrBinOp::StrictEq),
    (BinOp::Ne, IrBinOp::StrictNe),
    (BinOp::Lt, IrBinOp::Lt),
    (BinOp::Le, IrBinOp::Le),
    (BinOp::Gt, IrBinOp::Gt),
    (BinOp::Ge, IrBinOp::Ge),
    (BinOp::BAnd, IrBinOp::BitAnd),
    (BinOp::BOr, IrBinOp::BitOr),
    (BinOp::BXor, IrBinOp::BitXor),
    (BinOp::Shl, IrBinOp::Shl),
    (BinOp::Shr, IrBinOp::Shr),
];

fn direct_binop(op: BinOp) -> IrBinOp {
    DIRECT_BIN_OPS
        .iter()
        .find(|(b, _)| *b == op)
        .map(|(_, ir)| *ir)
        .expect("non-direct binary op handled earlier")
}

fn num_const(expr: &Expr) -> Option<f64> {
    match strip_parens(expr) {
        Expr::Num(n) => Some(*n),
        Expr::Unary(UnOp::Neg, inner) => {
            if let Expr::Num(n) = strip_parens(inner) {
                Some(-*n)
            } else {
                None
            }
        }
        _ => None,
    }
}

fn positive_const(expr: &Expr) -> Option<f64> {
    num_const(expr).filter(|&n| n > ZERO && n.is_finite())
}

fn nonzero_const(expr: &Expr) -> Option<f64> {
    num_const(expr).filter(|&n| n != ZERO && n.is_finite())
}
