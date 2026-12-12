//! Lua 5.4 table constructor bytecode emission (record literals, 1-based sequences, and mixed tables).

use super::Compiler;
use super::expr::peel_parens;
use super::scope::HELPER_APPEND_TAIL;
use crate::ast::{CallExpr, Expr, LValue, Stmt, TableField, UnOp};
use quench_runtime::bytecode::{Atom, ProgramBuilder, Register};
use quench_runtime::bytecode::{Emit as _, Operations as _};
use rustc_hash::FxHashSet;

const ONE_BASED_FLAG: u16 = 1;
const APPEND_HELPER_ARG_COUNT: u16 = 3;
const MIN_RECORD_FIELD_WRITES: usize = 2;

#[derive(Default)]
struct RecordUsage {
    has_func_decl: bool,
    has_setmetatable: bool,
    named_writes: usize,
    has_index_or_len: bool,
}

pub(super) fn is_empty_table_expr(expr: &Expr) -> bool {
    matches!(peel_parens(expr), Expr::Table { fields, .. } if fields.is_empty())
}

pub(super) fn is_setmetatable_name(callee: &Expr) -> bool {
    matches!(peel_parens(callee), Expr::Name(n, _) if n == "setmetatable")
}

pub(super) fn pure_named_table_fields(expr: &Expr) -> Option<&[TableField]> {
    let Expr::Table { fields, .. } = peel_parens(expr) else {
        return None;
    };
    (!fields.is_empty() && fields.iter().all(|f| matches!(f, TableField::Named(..))))
        .then_some(fields.as_slice())
}

pub(super) fn is_indexed_table_local(name: &str, stmts: &[Stmt]) -> bool {
    let mut usage = RecordUsage::default();
    scan_record_stmts(name, stmts, &mut usage);
    usage.has_index_or_len
}

pub(super) fn is_record_empty_table(name: &str, stmts: &[Stmt]) -> bool {
    let mut usage = RecordUsage::default();
    scan_record_stmts(name, stmts, &mut usage);
    !usage.has_index_or_len
        && (usage.has_func_decl
            || usage.has_setmetatable
            || usage.named_writes >= MIN_RECORD_FIELD_WRITES)
}

fn is_named(expr: &Expr, name: &str) -> bool {
    matches!(peel_parens(expr), Expr::Name(n, _) if n == name)
}

fn scan_record_stmts(name: &str, stmts: &[Stmt], usage: &mut RecordUsage) {
    for stmt in stmts {
        if scan_record_stmt(name, stmt, usage) {
            break;
        }
    }
}

fn scan_record_stmt(name: &str, stmt: &Stmt, usage: &mut RecordUsage) -> bool {
    match stmt {
        Stmt::Local { names, values, .. } => {
            for expr in values {
                scan_record_expr(name, expr, usage);
            }
            names.iter().any(|(n, _)| n == name)
        }
        Stmt::LocalFunc { name: fname, .. } => fname == name,
        Stmt::FuncDecl { path, .. } => {
            if path.first().is_some_and(|p| p == name) {
                usage.has_func_decl = true;
            }
            false
        }
        Stmt::Assign { targets, values, .. } => {
            scan_record_assign(name, targets, values, usage);
            false
        }
        Stmt::Call(call) => {
            scan_record_call(name, call, usage);
            false
        }
        Stmt::Return { values, .. } => {
            values.iter().for_each(|e| scan_record_expr(name, e, usage));
            false
        }
        _ => {
            scan_record_control(name, stmt, usage);
            false
        }
    }
}

fn scan_record_assign(name: &str, targets: &[LValue], values: &[Expr], usage: &mut RecordUsage) {
    for target in targets {
        match target {
            LValue::Field { table, .. } if is_named(table, name) => usage.named_writes += 1,
            LValue::Field { table, .. } => scan_record_expr(name, table, usage),
            LValue::Index { table, key, .. } => {
                if is_named(table, name) {
                    usage.has_index_or_len = true;
                }
                scan_record_expr(name, table, usage);
                scan_record_expr(name, key, usage);
            }
            LValue::Name { .. } => {}
        }
    }
    values.iter().for_each(|e| scan_record_expr(name, e, usage));
}

fn scan_record_control(name: &str, stmt: &Stmt, usage: &mut RecordUsage) {
    match stmt {
        Stmt::Do { body } | Stmt::While { body, .. } | Stmt::Repeat { body, .. } => {
            scan_record_stmts(name, &body.stmts, usage);
        }
        Stmt::If { branches, else_block } => {
            for (cond, body) in branches {
                scan_record_expr(name, cond, usage);
                scan_record_stmts(name, &body.stmts, usage);
            }
            if let Some(blk) = else_block {
                scan_record_stmts(name, &blk.stmts, usage);
            }
        }
        Stmt::ForNum { body, .. } | Stmt::ForIn { body, .. } => {
            scan_record_stmts(name, &body.stmts, usage);
        }
        _ => {}
    }
}

fn scan_record_call(name: &str, call: &CallExpr, usage: &mut RecordUsage) {
    if call.method.is_none()
        && is_setmetatable_name(&call.callee)
        && call.args.first().is_some_and(|arg| is_named(arg, name))
    {
        usage.has_setmetatable = true;
    }
    scan_record_expr(name, &call.callee, usage);
    for arg in &call.args {
        scan_record_expr(name, arg, usage);
    }
}

fn scan_record_expr(name: &str, expr: &Expr, usage: &mut RecordUsage) {
    match expr {
        Expr::Paren(inner, _) | Expr::Field { table: inner, .. } => {
            scan_record_expr(name, inner, usage);
        }
        Expr::Unary { op, expr, .. } => {
            if *op == UnOp::Len && is_named(expr, name) {
                usage.has_index_or_len = true;
            }
            scan_record_expr(name, expr, usage);
        }
        Expr::Index { table, key, .. } => {
            if is_named(table, name) {
                usage.has_index_or_len = true;
            }
            scan_record_expr(name, table, usage);
            scan_record_expr(name, key, usage);
        }
        Expr::Binary { left, right, .. } => {
            scan_record_expr(name, left, usage);
            scan_record_expr(name, right, usage);
        }
        Expr::Call(call) => scan_record_call(name, call, usage),
        _ => {}
    }
}

impl Compiler {
    pub(super) fn compile_table(&mut self, fields: &[TableField], dst: Register) {
        if fields.is_empty() {
            self.fn_mut()
                .code
                .emit_make_array(dst, 0, ONE_BASED_FLAG, 0);
            return;
        }
        if let Some(names) = unique_record_fields(fields, &mut self.prog) {
            self.compile_record_table(&names, fields, dst);
            return;
        }
        if fields
            .iter()
            .all(|f| matches!(f, TableField::Positional(_)))
        {
            self.compile_positional_table(fields, dst);
            return;
        }
        self.compile_mixed_table(fields, dst);
    }

    fn compile_record_table(&mut self, atoms: &[Atom], fields: &[TableField], dst: Register) {
        let base = self.fn_mut().next_reg;
        let vals = self.fn_mut().alloc_regs(fields.len() as u16);
        for (i, field) in fields.iter().enumerate() {
            let TableField::Named(_, expr) = field else {
                unreachable!("verified pure named table");
            };
            self.compile_expr_single(expr, vals + i as u16);
        }
        let site = self.prog.add_object_site(atoms);
        self.fn_mut()
            .code
            .make_object(dst, vals, fields.len() as u16, site);
        self.fn_mut().next_reg = base;
    }

    fn compile_positional_table(&mut self, fields: &[TableField], dst: Register) {
        let last_multival = matches!(
            fields.last(),
            Some(TableField::Positional(expr)) if expr.is_multival()
        );
        if !last_multival {
            self.compile_dense_one_based(fields, dst);
            return;
        }
        self.compile_mixed_table(fields, dst);
    }

    fn compile_dense_one_based(&mut self, fields: &[TableField], dst: Register) {
        let base = self.fn_mut().next_reg;
        let len = fields.len();
        let vals = self.fn_mut().alloc_regs(len as u16);
        for (i, field) in fields.iter().enumerate() {
            let TableField::Positional(expr) = field else {
                unreachable!("verified positional field");
            };
            self.compile_expr_single(expr, vals + i as u16);
        }
        self.fn_mut()
            .code
            .emit_make_array(dst, 0, ONE_BASED_FLAG, len as u32);
        for i in 0..len {
            self.fn_mut()
                .code
                .emit_define_array_element(vals + i as u16, dst, i as u32);
        }
        self.fn_mut().next_reg = base;
    }

    pub(super) fn compile_mixed_table(&mut self, fields: &[TableField], dst: Register) {
        let base = self.fn_mut().next_reg;
        self.fn_mut()
            .code
            .emit_make_array(dst, 0, ONE_BASED_FLAG, 0);
        let mut next_array_idx: i64 = 1;
        let last_idx = fields.len().saturating_sub(1);
        for (idx, field) in fields.iter().enumerate() {
            match field {
                TableField::Positional(expr) if idx == last_idx && expr.is_multival() => {
                    self.append_multival_tail(dst, next_array_idx, expr);
                }
                TableField::Positional(expr) => {
                    self.set_int_key(dst, next_array_idx, expr);
                    next_array_idx += 1;
                }
                TableField::Named(name, expr) => {
                    let atom = self.prog.intern(name);
                    let site = self.prog.next_cache_site();
                    let tmp = self.fn_mut().alloc_reg();
                    self.compile_expr_single(expr, tmp);
                    self.fn_mut().code.emit_set_field(tmp, dst, site, atom);
                    self.fn_mut().next_reg = tmp;
                }
                TableField::Indexed(key_expr, val_expr) => {
                    self.set_indexed_field(dst, key_expr, val_expr);
                }
            }
        }
        self.fn_mut().next_reg = base;
    }

    fn set_int_key(&mut self, tbl: Register, idx: i64, expr: &Expr) {
        let saved = self.fn_mut().next_reg;
        let key_reg = self.fn_mut().alloc_reg();
        let val_reg = self.fn_mut().alloc_reg();
        let kc = self.prog.const_exact_int(idx);
        self.fn_mut().code.emit_load_const(key_reg, kc);
        self.compile_expr_single(expr, val_reg);
        self.fn_mut().code.emit_set_index(val_reg, tbl, key_reg, 0);
        self.fn_mut().next_reg = saved;
    }

    fn set_indexed_field(&mut self, tbl: Register, key_expr: &Expr, val_expr: &Expr) {
        let saved = self.fn_mut().next_reg;
        let key_reg = self.fn_mut().alloc_reg();
        let val_reg = self.fn_mut().alloc_reg();
        self.compile_expr_single(key_expr, key_reg);
        self.compile_expr_single(val_expr, val_reg);
        self.fn_mut().code.emit_set_index(val_reg, tbl, key_reg, 0);
        self.fn_mut().next_reg = saved;
    }

    fn append_multival_tail(&mut self, tbl: Register, start_idx: i64, expr: &Expr) {
        let saved = self.fn_mut().next_reg;
        let helper_reg = self.fn_mut().alloc_reg();
        let undef_reg = self.fn_mut().alloc_reg();
        let tbl_arg = self.fn_mut().alloc_reg();
        let start_arg = self.fn_mut().alloc_reg();
        let first_arg = self.fn_mut().alloc_reg();
        let out_reg = self.fn_mut().alloc_reg();
        let helper_name = if matches!(expr, Expr::Vararg(_)) {
            super::scope::HELPER_APPEND_SPREAD
        } else {
            HELPER_APPEND_TAIL
        };
        self.emit_load_helper(helper_name, helper_reg);
        let cu = self.prog.const_undefined();
        self.fn_mut().code.emit_load_const(undef_reg, cu);
        self.fn_mut().code.emit_move(tbl_arg, tbl);
        let c_start = self.prog.const_exact_int(start_idx);
        self.fn_mut().code.emit_load_const(start_arg, c_start);
        match expr {
            Expr::Call(call) => self.compile_call_expr(call, first_arg, false),
            Expr::Vararg(_) => self.emit_load_vararg_slot(first_arg),
            _ => unreachable!("is_multival checked"),
        }
        self.emit_direct_call(
            helper_reg,
            undef_reg,
            tbl_arg,
            APPEND_HELPER_ARG_COUNT,
            out_reg,
            false,
        );
        self.fn_mut().next_reg = saved;
    }
}

fn unique_record_fields(fields: &[TableField], prog: &mut ProgramBuilder) -> Option<Vec<Atom>> {
    if fields.is_empty() || fields.len() > u16::MAX as usize {
        return None;
    }
    let mut seen = FxHashSet::default();
    let mut atoms = Vec::with_capacity(fields.len());
    for field in fields {
        let TableField::Named(name, _) = field else {
            return None;
        };
        if !seen.insert(name.as_str()) {
            return None;
        }
        atoms.push(prog.intern(name));
    }
    Some(atoms)
}
