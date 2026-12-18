//! Packed-array (`ARR_VAL` / primitive), `SizedArr`, and element-type promotion helpers.

use crate::abi::ARR_VAL;
use crate::hir::*;
use crate::types::Analyzer;
use crate::types_lattice::*;

#[derive(Clone, Debug)]
pub(crate) struct SiteFieldWrite {
    pub(crate) key: StrId,
    pub(crate) ty: ValType,
    pub(crate) sites: SiteMask,
    pub(crate) in_ctor: bool,
    pub(crate) maybe_nil_write: bool,
}

impl<'a> Analyzer<'a> {
    pub(crate) fn record_site_field_write(
        &mut self,
        site: usize,
        key: StrId,
        ty: ValType,
        val_sites: SiteMask,
        in_ctor: bool,
    ) {
        let maybe_nil = ty == ValType::Nil
            || ty == ValType::Any
            || ty == ValType::Unknown
            || ty == ValType::IntOrNil
            || matches!(ty, ValType::Arr(_, true, _, _) | ValType::SizedArr(_, true, _))
            || val_sites.has_nil();
        let row = &mut self.site_field_writes[site];
        if let Some(entry) = row.iter_mut().find(|e| e.key == key) {
            entry.ty = entry.ty.join(ty);
            let _ = join_site(&mut entry.sites, val_sites, ty);
            entry.in_ctor |= in_ctor;
            entry.maybe_nil_write |= maybe_nil;
        } else {
            let mut sites = SiteMask::EMPTY;
            let _ = join_site(&mut sites, val_sites, ty);
            row.push(SiteFieldWrite { key, ty, sites, in_ctor, maybe_nil_write: maybe_nil });
        }
    }

    pub(crate) fn detect_sized_arr_sites(&mut self) {
        let n = self.prog.num_table_sites;
        let arr_kinds = self.compute_site_arr_kinds();
        self.site_sized_key = vec![None; n];
        if self.unknown_dyn_str_read
            || self.unknown_dyn_str_write
            || self.unknown_meta_site
            || self.unknown_len_site
        {
            return;
        }
        let ctor_seq_init = self.compute_seq_init_fields();
        for (si, kind_opt) in arr_kinds.iter().enumerate() {
            if kind_opt.is_some()
                || !self.site_has_int_index[si]
                || self.site_uses_len[si]
                || self.site_bad_escape[si]
                || self.meta_related_sites.contains_site(si)
                || self.dyn_str_read_sites.contains_site(si)
                || self.dyn_str_write_sites.contains_site(si)
            {
                continue;
            }
            if let Some(sk) = self.unique_int_sized_key(si, &ctor_seq_init) {
                self.site_sized_key[si] = Some(sk);
            }
        }
    }

    fn unique_int_sized_key(&self, si: usize, seq_init: &[(usize, StrId)]) -> Option<StrId> {
        let writes = &self.site_field_writes[si];
        if writes.len() != 1 {
            return None;
        }
        let w = &writes[0];
        if w.ty != ValType::Int || w.maybe_nil_write || self.unknown_field_write_keys[w.key.0 as usize] {
            return None;
        }
        let init_ok = w.in_ctor || seq_init.contains(&(si, w.key));
        init_ok.then_some(w.key)
    }

    fn compute_seq_init_fields(&self) -> Vec<(usize, StrId)> {
        let mut out = Vec::new();
        for (fi, f) in self.prog.funcs.iter().enumerate() {
            if !self.func_reachable[fi] {
                continue;
            }
            collect_seq_inits_in_block(&f.body, &mut out);
        }
        out
    }

    pub(crate) fn verify_sized_arr_field_uses(&mut self) {
        let mut bad = vec![false; self.prog.num_table_sites];
        for (fi, f) in self.prog.funcs.iter().enumerate() {
            if !self.func_reachable[fi] {
                continue;
            }
            self.check_block_sized_field_uses(fi, &f.body, &mut bad);
        }
        for (si, is_bad) in bad.into_iter().enumerate() {
            if is_bad {
                self.site_sized_key[si] = None;
            }
        }
    }

    fn check_block_sized_field_uses(&self, fi: usize, b: &IrBlock, bad: &mut [bool]) {
        for s in &b.stmts {
            match s {
                IrStmt::Do(ib)
                | IrStmt::While { body: ib, .. }
                | IrStmt::Repeat { body: ib, .. }
                | IrStmt::ForNum { body: ib, .. }
                | IrStmt::ForIn { body: ib, .. } => {
                    if let IrStmt::While { cond, .. } | IrStmt::Repeat { cond, .. } = s {
                        self.check_expr_sized_field_uses(fi, cond, bad);
                    } else if let IrStmt::ForNum { start, stop, step, .. } = s {
                        self.check_expr_sized_field_uses(fi, start, bad);
                        self.check_expr_sized_field_uses(fi, stop, bad);
                        if let Some(st) = step {
                            self.check_expr_sized_field_uses(fi, st, bad);
                        }
                    } else if let IrStmt::ForIn { iters, .. } = s {
                        iters.iter().for_each(|e| self.check_expr_sized_field_uses(fi, e, bad));
                    }
                    self.check_block_sized_field_uses(fi, ib, bad);
                }
                IrStmt::Local { values, .. } | IrStmt::Return(values) => {
                    values.iter().for_each(|e| self.check_expr_sized_field_uses(fi, e, bad));
                }
                IrStmt::Assign { targets, values } => {
                    for lv in targets {
                        match lv {
                            IrLValue::Field { table, key } => {
                                self.check_field_access_site(fi, table, *key, bad);
                            }
                            IrLValue::Index { table, key } => {
                                self.check_expr_sized_field_uses(fi, table, bad);
                                self.check_expr_sized_field_uses(fi, key, bad);
                            }
                            _ => {}
                        }
                    }
                    values.iter().for_each(|e| self.check_expr_sized_field_uses(fi, e, bad));
                }
                IrStmt::Call(c) => {
                    self.check_expr_sized_field_uses(fi, &c.callee, bad);
                    c.args.iter().for_each(|e| self.check_expr_sized_field_uses(fi, e, bad));
                }
                IrStmt::If { branches, else_block } => {
                    for (c, ib) in branches {
                        self.check_expr_sized_field_uses(fi, c, bad);
                        self.check_block_sized_field_uses(fi, ib, bad);
                    }
                    if let Some(eb) = else_block {
                        self.check_block_sized_field_uses(fi, eb, bad);
                    }
                }
                IrStmt::Break => {}
            }
        }
    }

    fn check_expr_sized_field_uses(&self, fi: usize, e: &IrExpr, bad: &mut [bool]) {
        match e {
            IrExpr::Field { table, key } => self.check_field_access_site(fi, table, *key, bad),
            IrExpr::Index { table, key } | IrExpr::Binary { left: table, right: key, .. } => {
                self.check_expr_sized_field_uses(fi, table, bad);
                self.check_expr_sized_field_uses(fi, key, bad);
            }
            IrExpr::Unary { expr: inner, .. } => self.check_expr_sized_field_uses(fi, inner, bad),
            IrExpr::Call(c) => {
                self.check_expr_sized_field_uses(fi, &c.callee, bad);
                c.args.iter().for_each(|a| self.check_expr_sized_field_uses(fi, a, bad));
            }
            IrExpr::Table { fields, .. } => {
                for f in fields {
                    match f {
                        IrTableField::Positional(a) | IrTableField::Named(_, a) => {
                            self.check_expr_sized_field_uses(fi, a, bad);
                        }
                        IrTableField::Indexed(k, v) => {
                            self.check_expr_sized_field_uses(fi, k, bad);
                            self.check_expr_sized_field_uses(fi, v, bad);
                        }
                    }
                }
            }
            _ => {}
        }
    }

    fn check_field_access_site(&self, fi: usize, table: &IrExpr, key: StrId, bad: &mut [bool]) {
        self.check_expr_sized_field_uses(fi, table, bad);
        let (ty, sites) = self.peek_expr_type_sites(fi, table);
        for site in sites.iter_sites() {
            if let Some(sk) = self.site_sized_key[site]
                && (sk != key || !matches!(ty, ValType::SizedArr(k, _, _) if k == sk))
            {
                bad[site] = true;
            }
        }
    }

    pub(crate) fn compute_arr_elem_groups(&mut self, kinds: &[Option<u16>]) {
        self.arr_elem_types = vec![ValType::Any];
        self.site_arr_elem_id = vec![0; self.prog.num_table_sites];
        for si in 0..self.prog.num_table_sites {
            let is_val_arr = kinds[si] == Some(ARR_VAL) || self.site_sized_key[si].is_some();
            if !is_val_arr || self.site_elem_types[si] == ValType::Unknown {
                continue;
            }
            let elem_ty = self.site_elem_types[si].join(ValType::Nil);
            if elem_ty == ValType::Any || elem_ty == ValType::Unknown {
                continue;
            }
            if let Some(pos) = self.arr_elem_types.iter().position(|t| *t == elem_ty) {
                self.site_arr_elem_id[si] = pos as u16;
            } else {
                let id = self.arr_elem_types.len() as u16;
                self.arr_elem_types.push(elem_ty);
                self.site_arr_elem_id[si] = id;
            }
        }
    }
}

fn collect_seq_inits_in_block(b: &IrBlock, out: &mut Vec<(usize, StrId)>) {
    for win in b.stmts.windows(2) {
        if let (
            IrStmt::Local { locals, values },
            IrStmt::Assign { targets, values: avs },
        ) = (&win[0], &win[1])
            && locals.len() == 1
            && values.len() == 1
            && let IrExpr::Table { site, .. } = values[0]
            && targets.len() == 1
            && avs.len() == 1
            && let IrLValue::Field { table: IrExpr::Local(l), key } = &targets[0]
            && *l == locals[0]
            && !expr_mentions_local(&avs[0], locals[0])
        {
            out.push((site.0 as usize, *key));
        }
    }
    for s in &b.stmts {
        match s {
            IrStmt::Do(ib)
            | IrStmt::While { body: ib, .. }
            | IrStmt::Repeat { body: ib, .. }
            | IrStmt::ForNum { body: ib, .. }
            | IrStmt::ForIn { body: ib, .. } => collect_seq_inits_in_block(ib, out),
            IrStmt::If { branches, else_block } => {
                branches.iter().for_each(|(_, ib)| collect_seq_inits_in_block(ib, out));
                if let Some(eb) = else_block {
                    collect_seq_inits_in_block(eb, out);
                }
            }
            _ => {}
        }
    }
}

pub(crate) fn expr_mentions_local(e: &IrExpr, lid: LocalId) -> bool {
    match e {
        IrExpr::Local(l) => *l == lid,
        IrExpr::Field { table, .. } | IrExpr::Unary { expr: table, .. } => expr_mentions_local(table, lid),
        IrExpr::Index { table, key } | IrExpr::Binary { left: table, right: key, .. } => {
            expr_mentions_local(table, lid) || expr_mentions_local(key, lid)
        }
        IrExpr::Call(c) => {
            expr_mentions_local(&c.callee, lid) || c.args.iter().any(|a| expr_mentions_local(a, lid))
        }
        IrExpr::Table { fields, .. } => fields.iter().any(|f| match f {
            IrTableField::Positional(a) | IrTableField::Named(_, a) => expr_mentions_local(a, lid),
            IrTableField::Indexed(k, v) => expr_mentions_local(k, lid) || expr_mentions_local(v, lid),
        }),
        _ => false,
    }
}
