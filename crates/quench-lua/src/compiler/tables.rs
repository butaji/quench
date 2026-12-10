//! Lua 5.4 table constructor bytecode emission (record literals, 1-based sequences, and mixed tables).

use super::Compiler;
use super::scope::HELPER_APPEND_TAIL;
use crate::ast::{Expr, TableField};
use quench_runtime::bytecode::{Atom, Op, ProgramBuilder, Register};
use rustc_hash::FxHashSet;

const ONE_BASED_FLAG: u16 = 1;
const RECORD_PAIR_COUNT: usize = 2;
const APPEND_HELPER_ARG_COUNT: u16 = 3;

impl Compiler {
    pub(super) fn compile_table(&mut self, fields: &[TableField], dst: Register) {
        if fields.is_empty() {
            self.fn_mut().emit(Op::MakeArray, dst, 0, ONE_BASED_FLAG, 0);
            return;
        }
        if let Some(names) = unique_record_fields(fields, &mut self.prog) {
            self.compile_record_table(&names, fields, dst);
            return;
        }
        if fields.iter().all(|f| matches!(f, TableField::Positional(_))) {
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
        if fields.len() == RECORD_PAIR_COUNT {
            self.fn_mut()
                .emit(Op::MakeObject2, dst, vals, vals + 1, site);
        } else {
            self.fn_mut()
                .emit(Op::MakeObjectLiteral, dst, vals, fields.len() as u16, site);
        }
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
            .emit(Op::MakeArray, dst, 0, ONE_BASED_FLAG, len as u32);
        for i in 0..len {
            self.fn_mut()
                .emit(Op::DefineArrayElement, vals + i as u16, dst, 0, i as u32);
        }
        self.fn_mut().next_reg = base;
    }

    fn compile_mixed_table(&mut self, fields: &[TableField], dst: Register) {
        let base = self.fn_mut().next_reg;
        self.fn_mut().emit(Op::MakeArray, dst, 0, ONE_BASED_FLAG, 0);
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
                    self.fn_mut().emit(Op::SetField, tmp, dst, site, atom);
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
        self.fn_mut().emit(Op::LoadConst, key_reg, 0, 0, kc);
        self.compile_expr_single(expr, val_reg);
        self.fn_mut().emit(Op::SetIndex, val_reg, tbl, key_reg, 0);
        self.fn_mut().next_reg = saved;
    }

    fn set_indexed_field(&mut self, tbl: Register, key_expr: &Expr, val_expr: &Expr) {
        let saved = self.fn_mut().next_reg;
        let key_reg = self.fn_mut().alloc_reg();
        let val_reg = self.fn_mut().alloc_reg();
        self.compile_expr_single(key_expr, key_reg);
        self.compile_expr_single(val_expr, val_reg);
        self.fn_mut().emit(Op::SetIndex, val_reg, tbl, key_reg, 0);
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
        self.fn_mut().emit(Op::LoadConst, undef_reg, 0, 0, cu);
        self.fn_mut().emit(Op::Move, tbl_arg, tbl, 0, 0);
        let c_start = self.prog.const_exact_int(start_idx);
        self.fn_mut().emit(Op::LoadConst, start_arg, 0, 0, c_start);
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
    if fields.len() < RECORD_PAIR_COUNT || fields.len() > u16::MAX as usize {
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
