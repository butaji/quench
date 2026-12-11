//! Table constructor, property access, and lvalue store lowering for Lua AST.

use super::{FnCx, expr::strip_parens, lua_bytes_to_string};
use crate::ast::{Expr, Field};
use quench_runtime::{IrConst, Reg};

const MAX_LITERAL_ARRAY_LEN: usize = 8;

impl<'a, 'p, 'b> FnCx<'a, 'p, 'b> {
    /// Lowers a Lua `{ ... }` table literal into `dst`.
    pub(super) fn lower_table(&mut self, fields: &'a [Field], dst: Reg) {
        if fields.is_empty() {
            self.fb.make_array(dst, 0);
            return;
        }
        if let Some(pairs) = extract_named_record(fields) {
            self.lower_record_table(pairs, dst);
            return;
        }
        if fields.len() <= MAX_LITERAL_ARRAY_LEN
            && fields.iter().all(|f| matches!(f, Field::Positional(_)))
        {
            self.lower_dense_literal_array(fields, dst);
            return;
        }
        self.lower_mixed_or_array_table(fields, dst);
    }

    fn lower_record_table(&mut self, pairs: Vec<(String, &'a Expr)>, dst: Reg) {
        let mark = self.fb.reg_mark();
        let values_base = self.fb.alloc_reg_window(pairs.len() as u16);
        let mut keys = Vec::with_capacity(pairs.len());
        for (idx, (key, val_expr)) in pairs.into_iter().enumerate() {
            keys.push(key);
            self.expr_into(val_expr, values_base + idx as Reg);
        }
        let key_refs: Vec<&str> = keys.iter().map(String::as_str).collect();
        self.fb.make_object_literal(dst, &key_refs, values_base);
        self.fb.free_regs_to(mark);
    }

    fn lower_dense_literal_array(&mut self, fields: &'a [Field], dst: Reg) {
        if let Some(consts) = extract_const_positional(fields) {
            self.fb.make_const_array(dst, &consts);
            return;
        }
        let mark = self.fb.reg_mark();
        let mut vals = Vec::with_capacity(fields.len());
        for field in fields {
            let Field::Positional(expr) = field else {
                continue;
            };
            vals.push(self.eval_expr(expr));
        }
        self.fb.make_array(dst, (vals.len() + 1) as u32);
        self.fb.define_array_element(dst, self.undef_reg, 0);
        for (idx, reg) in vals.into_iter().enumerate() {
            self.fb.define_array_element(dst, reg, (idx + 1) as u32);
        }
        self.fb.free_regs_to(mark);
    }

    fn lower_mixed_or_array_table(&mut self, fields: &'a [Field], dst: Reg) {
        if has_named_length_field(fields) {
            self.lower_object_indexed_table(fields, dst);
            return;
        }
        let positional_count = fields
            .iter()
            .filter(|f| matches!(f, Field::Positional(_)))
            .count();
        self.fb.make_array(dst, (positional_count + 1) as u32);
        self.fb.define_array_element(dst, self.undef_reg, 0);
        let mark = self.fb.reg_mark();
        let val = self.fb.alloc_reg();
        let mut next_index = 1u32;
        for field in fields {
            match field {
                Field::Positional(expr) => {
                    self.expr_into(expr, val);
                    self.fb.define_array_element(dst, val, next_index);
                    next_index += 1;
                }
                Field::Named(key_expr, val_expr) => {
                    self.store_table_field(dst, key_expr, val_expr, val);
                }
            }
        }
        self.fb.free_regs_to(mark);
    }

    fn lower_object_indexed_table(&mut self, fields: &'a [Field], dst: Reg) {
        self.fb.make_object(dst);
        let mark = self.fb.reg_mark();
        let key_reg = self.fb.alloc_reg();
        let val = self.fb.alloc_reg();
        let mut next_index = 1u32;
        for field in fields {
            match field {
                Field::Positional(expr) => {
                    self.fb.load_const(key_reg, IrConst::Number(f64::from(next_index)));
                    self.expr_into(expr, val);
                    self.fb.set_index(dst, key_reg, val);
                    next_index += 1;
                }
                Field::Named(key_expr, val_expr) => {
                    self.store_table_field(dst, key_expr, val_expr, val);
                }
            }
        }
        self.fb.free_regs_to(mark);
    }

    fn store_table_field(&mut self, tbl: Reg, key_expr: &'a Expr, val_expr: &'a Expr, tmp_val: Reg) {
        if let Some(name) = literal_field_name(key_expr) {
            self.expr_into(val_expr, tmp_val);
            self.fb.set_field(tbl, &name, tmp_val);
            return;
        }
        let mark = self.fb.reg_mark();
        let key_reg = self.eval_expr(key_expr);
        self.expr_into(val_expr, tmp_val);
        self.fb.set_index(tbl, key_reg, tmp_val);
        self.fb.free_regs_to(mark);
    }

    /// Reads `obj[key]` (or `obj.name` when key is a safe string literal) into `dst`.
    pub(super) fn lower_index_get(&mut self, obj: &'a Expr, key: &'a Expr, dst: Reg) {
        let mark = self.fb.reg_mark();
        let obj_reg = self.eval_expr(obj);
        if let Some(name) = literal_field_name(key) {
            self.fb.get_field(dst, obj_reg, &name);
        } else {
            let key_reg = self.eval_expr(key);
            self.fb.get_index(dst, obj_reg, key_reg);
        }
        self.fb.free_regs_to(mark);
    }

    /// Stores `val` into `target` (`Local`, `Global`, or `Index`).
    pub(super) fn store_lvalue(&mut self, target: &'a Expr, val: Reg) {
        match strip_parens(target) {
            Expr::Local(var) => self.store_var(var, val, false),
            Expr::Global(name) => self.fb.store_global(name, val),
            Expr::Index(obj, key) => {
                let mark = self.fb.reg_mark();
                let obj_reg = self.eval_expr(obj);
                if let Some(name) = literal_field_name(key) {
                    self.fb.set_field(obj_reg, &name, val);
                } else {
                    let key_reg = self.eval_expr(key);
                    self.fb.set_index(obj_reg, key_reg, val);
                }
                self.fb.free_regs_to(mark);
            }
            _ => {}
        }
    }
}

fn extract_const_positional(fields: &[Field]) -> Option<Vec<IrConst>> {
    let mut out = Vec::with_capacity(fields.len() + 1);
    out.push(IrConst::Undefined);
    for field in fields {
        let Field::Positional(expr) = field else {
            return None;
        };
        out.push(expr_to_ir_const(expr)?);
    }
    Some(out)
}

fn expr_to_ir_const(expr: &Expr) -> Option<IrConst> {
    Some(match strip_parens(expr) {
        Expr::Nil => IrConst::Undefined,
        Expr::True => IrConst::Bool(true),
        Expr::False => IrConst::Bool(false),
        Expr::Num(n) => IrConst::Number(*n),
        Expr::Str(bytes) => IrConst::Str(lua_bytes_to_string(bytes)),
        _ => return None,
    })
}

fn literal_field_name(expr: &Expr) -> Option<String> {
    if let Expr::Str(bytes) = strip_parens(expr) {
        let name = lua_bytes_to_string(bytes);
        if !name.is_empty() && name != "__proto__" && name != "length" {
            return Some(name);
        }
    }
    None
}

fn has_named_length_field(fields: &[Field]) -> bool {
    fields.iter().any(|field| match field {
        Field::Named(key_expr, _) => {
            matches!(strip_parens(key_expr), Expr::Str(bytes) if bytes == b"length")
        }
        Field::Positional(_) => false,
    })
}

fn extract_named_record(fields: &[Field]) -> Option<Vec<(String, &Expr)>> {
    let mut out = Vec::with_capacity(fields.len());
    for field in fields {
        let Field::Named(key_expr, val_expr) = field else {
            return None;
        };
        let key = literal_field_name(key_expr)?;
        out.push((key, val_expr));
    }
    Some(out)
}
