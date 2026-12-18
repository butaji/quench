//! Lua 5.4 table constructor bytecode emission (record literals, 1-based sequences, and mixed tables).

use super::Compiler;
use super::expr::peel_parens;
use super::scope::Helper;
use crate::ast::{CallExpr, Expr, LValue, LocalAttr, Stmt, TableField};
use quench_runtime::bytecode::{Atom, ProgramBuilder, Register};
use quench_runtime::bytecode::{Emit as _, Operations as _};
use rustc_hash::FxHashSet;

const ONE_BASED_FLAG: bool = true;
const APPEND_HELPER_ARG_COUNT: u16 = 3;

/// Storage for a fresh table whose first use is visible at its declaration.
/// Only the allocation changes. Every initializer still executes in source order.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum InitialStorage {
    Record,
    Sequence(u32),
}

pub(super) fn initial_storage(
    names: &[(String, LocalAttr)],
    values: &[Expr],
    rest: &[Stmt],
) -> Option<InitialStorage> {
    let ([(name, LocalAttr::None | LocalAttr::Const)], [init]) = (names, values) else {
        return None;
    };
    if !matches!(peel_parens(init), Expr::Table { fields, .. } if fields.is_empty()) {
        return None;
    }
    if starts_record(name, rest) {
        return Some(InitialStorage::Record);
    }
    rest.first()
        .and_then(|next| initial_extent(name, next))
        .map(InitialStorage::Sequence)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum RecordProbe {
    Record,
    Other,
    Skip,
}

/// Both function declaration spellings and ordinary named stores establish
/// the same layout demand, including across module `do ... end` blocks and
/// `setmetatable(name, ...)` calls that do not read `name` otherwise.
fn starts_record(name: &str, stmts: &[Stmt]) -> bool {
    matches!(probe_record_block(name, stmts), RecordProbe::Record)
}

fn probe_record_block(name: &str, stmts: &[Stmt]) -> RecordProbe {
    for stmt in stmts {
        match probe_record_stmt(name, stmt) {
            RecordProbe::Skip => {}
            found => return found,
        }
    }
    RecordProbe::Skip
}

fn probe_record_stmt(name: &str, stmt: &Stmt) -> RecordProbe {
    match stmt {
        Stmt::FuncDecl { path, method, .. } => func_decl_probe(name, path, method.is_some()),
        Stmt::Assign { targets, .. } => field_assign_probe(name, targets),
        Stmt::Do { body } => probe_record_block(name, &body.stmts),
        other if skippable_stmt(name, other) => RecordProbe::Skip,
        _ => RecordProbe::Other,
    }
}

fn func_decl_probe(name: &str, path: &[String], has_method: bool) -> RecordProbe {
    match (path, has_method) {
        ([root], true) | ([root, _], false) if root == name => RecordProbe::Record,
        _ => RecordProbe::Other,
    }
}

fn field_assign_probe(name: &str, targets: &[LValue]) -> RecordProbe {
    match targets {
        [LValue::Field { table, .. }]
            if matches!(peel_parens(table), Expr::Name(root, _) if root == name) =>
        {
            RecordProbe::Record
        }
        _ => RecordProbe::Other,
    }
}

fn skippable_stmt(name: &str, stmt: &Stmt) -> bool {
    match stmt {
        Stmt::LocalFunc { name: fn_name, .. } => fn_name != name,
        Stmt::Local { names, values, .. } => local_skippable(name, names, values),
        Stmt::Call(call) => is_setmetatable_on(call, name),
        _ => false,
    }
}

fn local_skippable(name: &str, names: &[(String, LocalAttr)], values: &[Expr]) -> bool {
    !names.iter().any(|(n, _)| n == name) && !values.iter().any(|v| expr_mentions(v, name))
}

fn is_setmetatable_on(call: &CallExpr, name: &str) -> bool {
    call.method.is_none()
        && matches!(peel_parens(&call.callee), Expr::Name(callee, _) if callee == "setmetatable")
        && matches!(call.args.first().map(peel_parens), Some(Expr::Name(arg, _)) if arg == name)
        && !call.args[1..].iter().any(|arg| expr_mentions(arg, name))
}

fn expr_mentions(expr: &Expr, name: &str) -> bool {
    match expr {
        Expr::Nil(_)
        | Expr::Bool(..)
        | Expr::Int(..)
        | Expr::Float(..)
        | Expr::Str(..)
        | Expr::Vararg(_) => false,
        Expr::Name(ident, _) => ident == name,
        Expr::Paren(inner, _) | Expr::Unary { expr: inner, .. } => expr_mentions(inner, name),
        Expr::Binary { left, right, .. } => expr_mentions(left, name) || expr_mentions(right, name),
        other => compound_mentions(other, name),
    }
}

fn compound_mentions(expr: &Expr, name: &str) -> bool {
    match expr {
        Expr::Field { table, .. } => expr_mentions(table, name),
        Expr::Index { table, key, .. } => expr_mentions(table, name) || expr_mentions(key, name),
        Expr::Table { fields, .. } => fields.iter().any(|f| table_field_mentions(f, name)),
        Expr::Call(call) => {
            expr_mentions(&call.callee, name) || call.args.iter().any(|a| expr_mentions(a, name))
        }
        _ => true,
    }
}

fn table_field_mentions(field: &TableField, name: &str) -> bool {
    match field {
        TableField::Positional(v) | TableField::Named(_, v) => expr_mentions(v, name),
        TableField::Indexed(k, v) => expr_mentions(k, name) || expr_mentions(v, name),
    }
}

/// Reserve holes only for a total dense initialization.
fn initial_extent(name: &str, next: &Stmt) -> Option<u32> {
    let Stmt::ForNum {
        var,
        start,
        stop,
        step,
        body,
        ..
    } = next
    else {
        return None;
    };
    if var == name || !matches!(peel_parens(start), Expr::Int(1, _)) {
        return None;
    }
    if step
        .as_ref()
        .is_some_and(|s| !matches!(peel_parens(s), Expr::Int(1, _)))
    {
        return None;
    }
    let Expr::Int(last, _) = peel_parens(stop) else {
        return None;
    };
    // Bound eager storage to a single u16-sized sequence, even for huge literal limits.
    let length = u16::try_from(*last).ok()?;
    initializes_each_slot(&body.stmts, name, var).then_some(u32::from(length))
}

/// Calls, control flow and reads of the table could expose a partially filled prefix.
fn initializes_each_slot(stmts: &[Stmt], name: &str, var: &str) -> bool {
    let [
        Stmt::Assign {
            targets, values, ..
        },
    ] = stmts
    else {
        return false;
    };
    let ([LValue::Index { table, key, .. }], [value]) = (targets.as_slice(), values.as_slice())
    else {
        return false;
    };
    let names = |expr: &Expr, expected: &str| matches!(peel_parens(expr), Expr::Name(n, _) if n == expected);
    let literal = matches!(
        peel_parens(value),
        Expr::Bool(..) | Expr::Int(..) | Expr::Float(..) | Expr::Str(..)
    );
    names(table, name) && names(key, var) && (literal || names(value, var))
}

impl Compiler {
    pub(super) fn emit_table_storage(&mut self, dst: Register, length: u32) {
        self.fn_mut()
            .code
            .emit_make_array(dst, false, ONE_BASED_FLAG, length);
    }

    pub(super) fn compile_table(&mut self, fields: &[TableField], dst: Register) {
        if fields.is_empty() {
            self.emit_table_storage(dst, 0);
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
            self.compile_expr_single(expr, vals.offset(i as u16));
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
            self.compile_expr_single(expr, vals.offset(i as u16));
        }
        self.emit_table_storage(dst, len as u32);
        for i in 0..len {
            self.fn_mut()
                .code
                .emit_define_array_element(vals.offset(i as u16), dst, i as u32);
        }
        self.fn_mut().next_reg = base;
    }

    fn compile_mixed_table(&mut self, fields: &[TableField], dst: Register) {
        let base = self.fn_mut().next_reg;
        self.emit_table_storage(dst, 0);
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
        self.fn_mut().code.emit_set_index(val_reg, tbl, key_reg, false);
        self.fn_mut().next_reg = saved;
    }

    fn set_indexed_field(&mut self, tbl: Register, key_expr: &Expr, val_expr: &Expr) {
        let saved = self.fn_mut().next_reg;
        let key_reg = self.fn_mut().alloc_reg();
        let val_reg = self.fn_mut().alloc_reg();
        self.compile_expr_single(key_expr, key_reg);
        self.compile_expr_single(val_expr, val_reg);
        self.fn_mut().code.emit_set_index(val_reg, tbl, key_reg, false);
        self.fn_mut().next_reg = saved;
    }

    fn append_multival_tail(&mut self, tbl: Register, start_idx: i64, expr: &Expr) {
        let saved = self.fn_mut().next_reg;
        let helper_reg = self.fn_mut().alloc_reg();
        let tbl_arg = self.fn_mut().alloc_reg();
        let start_arg = self.fn_mut().alloc_reg();
        let first_arg = self.fn_mut().alloc_reg();
        let out_reg = self.fn_mut().alloc_reg();
        let helper = if matches!(expr, Expr::Vararg(_)) {
            Helper::AppendSpread
        } else {
            Helper::AppendTail
        };
        self.emit_load_helper(helper, helper_reg);
        self.fn_mut().code.emit_move(tbl_arg, tbl);
        let c_start = self.prog.const_exact_int(start_idx);
        self.fn_mut().code.emit_load_const(start_arg, c_start);
        match expr {
            Expr::Call(call) => self.compile_call_expr(call, first_arg, false),
            Expr::Vararg(_) => self.emit_load_vararg_slot(first_arg),
            Expr::Nil(..)
            | Expr::Bool(..)
            | Expr::Int(..)
            | Expr::Float(..)
            | Expr::Str(..)
            | Expr::Name(..)
            | Expr::Paren(..)
            | Expr::Unary { .. }
            | Expr::Binary { .. }
            | Expr::Table { .. }
            | Expr::Function(..)
            | Expr::Field { .. }
            | Expr::Index { .. } => unreachable!("is_multival checked"),
        }
        self.emit_direct_call(helper_reg, tbl_arg, APPEND_HELPER_ARG_COUNT, out_reg, false);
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

#[cfg(test)]
mod tests {
    use super::*;

    fn storage(source: &str) -> Option<InitialStorage> {
        let block = crate::parser::parse_chunk(source.as_bytes()).unwrap();
        let Stmt::Local { names, values, .. } = &block.stmts[0] else {
            unreachable!()
        };
        initial_storage(names, values, &block.stmts[1..])
    }

    fn extent(source: &str) -> Option<u32> {
        match storage(source)? {
            InitialStorage::Sequence(length) => Some(length),
            InitialStorage::Record => None,
        }
    }

    #[test]
    fn a_named_first_write_selects_record_storage_for_its_own_receiver() {
        for write in [
            "function t:m() end",
            "function t.m() end",
            "t.x = 1",
            "do setmetatable(t, {__index = base}) function t:m() end end",
            "do local function helper() end local k = 1 function t:m() end end",
        ] {
            assert_eq!(storage(&format!("local t = {{}} {write}")), Some(InitialStorage::Record), "{write}");
        }
        for other in [
            "function t() end",
            "function t.sub:m() end",
            "function t.sub.m() end",
            "function other:m() end",
            "other.x = 1",
            "t[1] = 3",
            "t[key] = 3",
            "observe(t) t.x = 1",
            "do t[1] = 1 end",
            "do local t = {} t.x = 1 end",
            "do local alias = t t.x = 1 end",
            "do setmetatable(t, {__index = t}) function t:m() end end",
        ] {
            assert_eq!(storage(&format!("local t = {{}} {other}")), None, "{other}");
        }
    }

    #[test]
    fn a_total_fresh_prefix_has_a_static_extent() {
        assert_eq!(
            extent("local t = {} for i = 1, 81 do t[i] = i end"),
            Some(81)
        );
        assert_eq!(
            extent("local a <const> = {} for j = 1, 7, 1 do a[j] = false end"),
            Some(7)
        );
    }

    #[test]
    fn only_unobserved_contiguous_writes_can_reserve_holes() {
        for source in [
            "local t = {} for i = 1, 20 do t[i] = #t end",
            "local t = {} for i = 1, 20 do t[i] = next_value() end",
            "local t = {} for i = 1, 20, 2 do t[i] = i end",
            "local t = {} for i = 1, 20 do t[i] = i break end",
            "local t = {} for t = 1, 20 do t[t] = t end",
            "local t = {} for i = 1, 20 do t[i] = nil end",
            "local t = {} for i = 1, 20 do other[i] = i end",
            "local t = {} for i = 1, 65536 do t[i] = i end",
        ] {
            assert_eq!(extent(source), None, "{source}");
        }
    }
}
