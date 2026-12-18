//! Per-site prototype-chain method resolution and final per-call-site facts.

use crate::hir::*;
use crate::types::{Analyzer, MethodState};
use crate::types_lattice::*;

const MAX_PROTO_DEPTH: usize = 8;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum SiteMethodLookup {
    Found(FnMask),
    Pending,
    Fallback,
}

pub(crate) enum SiteCallOutcome {
    Propagated(Vec<FuncId>, Option<(ValType, SiteMask)>),
    Pending,
    Fallback,
}

impl<'a> Analyzer<'a> {
    pub(crate) fn record_site_field_fn(&mut self, si: usize, key: StrId, ty: ValType, fns: FnMask) -> bool {
        let Some(row) = self.site_field_fns.get_mut(si) else {
            return false;
        };
        if let Some(entry) = row.iter_mut().find(|(k, _)| *k == key) {
            join_fn(&mut entry.1, fns, ty)
        } else {
            let mut fm = FnMask::EMPTY;
            let ch = join_fn(&mut fm, fns, ty);
            row.push((key, fm));
            ch
        }
    }

    pub(crate) fn record_site_index_target(&mut self, si: usize, key: StrId, ty: ValType, val_sites: SiteMask) -> bool {
        if Some(key) != self.index_str_id {
            return false;
        }
        let Some(slot) = self.site_index_targets.get_mut(si) else {
            return false;
        };
        join_site(slot, val_sites, ty)
    }

    pub(crate) fn record_site_metatable(&mut self, t_sites: SiteMask, mt_ty: ValType, mt_sites: SiteMask) -> bool {
        if mt_ty == ValType::Nil || mt_sites.has_nil() {
            self.has_nil_setmetatable = true;
        }
        let mut changed = false;
        for si in t_sites.iter_sites() {
            if let Some(slot) = self.site_mt_sites.get_mut(si) {
                changed |= join_site(slot, mt_sites, mt_ty);
            }
        }
        changed
    }

    pub(crate) fn resolve_site_method_fns(&self, recv_sites: SiteMask, key: StrId) -> SiteMethodLookup {
        if !self.site_lookup_sound(recv_sites, key) {
            return SiteMethodLookup::Fallback;
        }
        let mut frontier = recv_sites;
        let mut visited = SiteMask::EMPTY;
        let mut found = FnMask::EMPTY;
        for _ in 0..MAX_PROTO_DEPTH {
            let Some((next_frontier, step_fns)) = self.step_proto_frontier(frontier, &mut visited, key) else {
                return SiteMethodLookup::Fallback;
            };
            found = found.union(step_fns);
            if found.is_mixed() {
                return SiteMethodLookup::Fallback;
            }
            if !next_frontier.has_any_site() {
                break;
            }
            frontier = next_frontier;
        }
        if found.has_any_fn() {
            SiteMethodLookup::Found(found)
        } else if !self.allow_pending_fallback {
            SiteMethodLookup::Pending
        } else {
            SiteMethodLookup::Fallback
        }
    }

    fn site_lookup_sound(&self, recv_sites: SiteMask, key: StrId) -> bool {
        self.methods_sound_active
            && !self.has_fn_index_metamethod
            && !self.unknown_meta_site
            && !self.unknown_field_write_keys[key.0 as usize]
            && !recv_sites.is_mixed()
            && recv_sites.has_any_site()
    }

    fn step_proto_frontier(
        &self,
        frontier: SiteMask,
        visited: &mut SiteMask,
        key: StrId,
    ) -> Option<(SiteMask, FnMask)> {
        let mut next = SiteMask::EMPTY;
        let mut step_fns = FnMask::EMPTY;
        for si in frontier.iter_sites() {
            if visited.contains_site(si) {
                continue;
            }
            *visited = visited.union(SiteMask::single(TableSiteId(si as u32)));
            if self.dyn_str_write_sites.contains_site(si) {
                return None;
            }
            if let Some((_, fm)) = self.site_field_fns.get(si).and_then(|r| r.iter().find(|(k, _)| *k == key)) {
                if fm.is_mixed() {
                    return None;
                }
                step_fns = step_fns.union(*fm);
            }
            next = next.union(self.collect_mt_index_targets(si)?);
        }
        Some((next, step_fns))
    }

    fn collect_mt_index_targets(&self, si: usize) -> Option<SiteMask> {
        let mt = self.site_mt_sites.get(si).copied().unwrap_or(SiteMask::EMPTY);
        if mt.is_mixed() {
            return None;
        }
        let mut out = SiteMask::EMPTY;
        for mi in mt.iter_sites() {
            let idx_t = self.site_index_targets.get(mi).copied().unwrap_or(SiteMask::EMPTY);
            if idx_t.is_mixed() {
                return None;
            }
            out = out.union(idx_t);
        }
        Some(out)
    }

    pub(crate) fn try_resolve_site_call(
        &self,
        fidx: usize,
        call: &IrCall,
        ct: ValType,
        cs: SiteMask,
    ) -> SiteCallOutcome {
        if let Some(m) = call.method {
            if ct == ValType::Unknown {
                return SiteCallOutcome::Pending;
            }
            return match self.resolve_site_method_fns(cs, m) {
                SiteMethodLookup::Found(fm) => {
                    SiteCallOutcome::Propagated(fm.iter_fns().map(|i| FuncId(i as u32)).collect(), Some((ct, cs)))
                }
                SiteMethodLookup::Pending => SiteCallOutcome::Pending,
                SiteMethodLookup::Fallback => SiteCallOutcome::Fallback,
            };
        }
        if let IrExpr::Field { table, key } = &*call.callee {
            let (rt, rs) = self.peek_expr_type_sites(fidx, table);
            if rt == ValType::Unknown {
                return SiteCallOutcome::Pending;
            }
            return match self.resolve_site_method_fns(rs, *key) {
                SiteMethodLookup::Found(fm) => {
                    SiteCallOutcome::Propagated(fm.iter_fns().map(|i| FuncId(i as u32)).collect(), None)
                }
                SiteMethodLookup::Pending => SiteCallOutcome::Pending,
                SiteMethodLookup::Fallback => SiteCallOutcome::Fallback,
            };
        }
        SiteCallOutcome::Fallback
    }

    pub(crate) fn peek_site_call_type_sites(
        &self,
        fidx: usize,
        call: &IrCall,
        ct: ValType,
        cs: SiteMask,
    ) -> Option<(ValType, SiteMask)> {
        let (rs, key, allow_unknown) = if let Some(m) = call.method {
            (cs, m, ct == ValType::Unknown)
        } else if let IrExpr::Field { table, key } = &*call.callee {
            let (rt, r_sites) = self.peek_expr_type_sites(fidx, table);
            (r_sites, *key, rt == ValType::Unknown)
        } else {
            return None;
        };
        if allow_unknown {
            return Some((ValType::Unknown, SiteMask::EMPTY));
        }
        match self.resolve_site_method_fns(rs, key) {
            SiteMethodLookup::Found(fm) => Some(self.join_fn_mask_returns(fm)),
            SiteMethodLookup::Pending => Some((ValType::Unknown, SiteMask::EMPTY)),
            SiteMethodLookup::Fallback => None,
        }
    }

    pub(crate) fn static_site_call_targets(&self, fidx: usize, call: &IrCall, ct: ValType, cs: SiteMask) -> Option<Vec<FuncId>> {
        let (rs, key) = if let Some(m) = call.method {
            if ct == ValType::Unknown {
                return None;
            }
            (cs, m)
        } else if let IrExpr::Field { table, key } = &*call.callee {
            let (rt, r_sites) = self.expr_type_sites_nonrec(fidx, table);
            if rt == ValType::Unknown {
                return None;
            }
            (r_sites, *key)
        } else {
            return None;
        };
        match self.resolve_site_method_fns(rs, key) {
            SiteMethodLookup::Found(fm) => Some(fm.iter_fns().map(|i| FuncId(i as u32)).collect()),
            SiteMethodLookup::Pending | SiteMethodLookup::Fallback => None,
        }
    }

    fn join_fn_mask_returns(&self, fm: FnMask) -> (ValType, SiteMask) {
        let mut ret_ty = ValType::Unknown;
        let mut ret_sites = SiteMask::EMPTY;
        for fi in fm.iter_fns() {
            ret_ty = ret_ty.join(self.func_returns[fi]);
            ret_sites = ret_sites.union(self.return_sites[fi]);
        }
        (ret_ty, ret_sites)
    }

    pub(crate) fn finalize_call_site_facts(&mut self) {
        let n = self.prog.num_calls;
        self.call_mono_target = vec![None; n];
        self.call_direct_no_pic = vec![false; n];
        self.call_all_sites_mono = vec![false; n];
        self.call_ret_types = vec![ValType::Unknown; n];
        for fidx in 0..self.prog.funcs.len() {
            if self.func_reachable[fidx] {
                self.collect_call_facts_block(fidx, &self.prog.funcs[fidx].body);
            }
        }
        for ty in &mut self.call_ret_types {
            if *ty == ValType::Unknown {
                *ty = ValType::Any;
            }
        }
    }

    fn collect_call_facts_block(&mut self, fidx: usize, b: &IrBlock) {
        for s in &b.stmts {
            self.collect_call_facts_stmt(fidx, s);
        }
    }

    fn collect_call_facts_stmt(&mut self, fidx: usize, s: &IrStmt) {
        match s {
            IrStmt::Do(ib) => self.collect_call_facts_block(fidx, ib),
            IrStmt::Assign { targets, values } => {
                targets.iter().for_each(|lv| self.collect_call_facts_lvalue(fidx, lv));
                values.iter().for_each(|e| self.collect_call_facts_expr(fidx, e));
            }
            IrStmt::Local { values, .. } | IrStmt::Return(values) => {
                values.iter().for_each(|e| self.collect_call_facts_expr(fidx, e));
            }
            IrStmt::Call(c) => self.collect_call_facts_call(fidx, c),
            _ => self.collect_call_facts_ctrl(fidx, s),
        }
    }

    fn collect_call_facts_ctrl(&mut self, fidx: usize, s: &IrStmt) {
        match s {
            IrStmt::If { branches, else_block } => {
                branches.iter().for_each(|(c, b)| {
                    self.collect_call_facts_expr(fidx, c);
                    self.collect_call_facts_block(fidx, b);
                });
                if let Some(eb) = else_block {
                    self.collect_call_facts_block(fidx, eb);
                }
            }
            IrStmt::While { cond, body } | IrStmt::Repeat { body, cond } => {
                self.collect_call_facts_expr(fidx, cond);
                self.collect_call_facts_block(fidx, body);
            }
            IrStmt::ForNum { start, stop, step, body, .. } => {
                [start, stop].into_iter().chain(step).for_each(|e| self.collect_call_facts_expr(fidx, e));
                self.collect_call_facts_block(fidx, body);
            }
            IrStmt::ForIn { iters, body, .. } => {
                iters.iter().for_each(|e| self.collect_call_facts_expr(fidx, e));
                self.collect_call_facts_block(fidx, body);
            }
            _ => {}
        }
    }

    fn collect_call_facts_lvalue(&mut self, fidx: usize, lv: &IrLValue) {
        match lv {
            IrLValue::Field { table, .. } => self.collect_call_facts_expr(fidx, table),
            IrLValue::Index { table, key } => {
                self.collect_call_facts_expr(fidx, table);
                self.collect_call_facts_expr(fidx, key);
            }
            _ => {}
        }
    }

    fn collect_call_facts_expr(&mut self, fidx: usize, e: &IrExpr) {
        match e {
            IrExpr::Unary { expr: inner, .. } | IrExpr::Field { table: inner, .. } => {
                self.collect_call_facts_expr(fidx, inner);
            }
            IrExpr::Binary { left, right, .. } | IrExpr::Index { table: left, key: right } => {
                self.collect_call_facts_expr(fidx, left);
                self.collect_call_facts_expr(fidx, right);
            }
            IrExpr::Call(c) => self.collect_call_facts_call(fidx, c),
            IrExpr::Table { fields, .. } => fields.iter().for_each(|f| match f {
                IrTableField::Positional(a) | IrTableField::Named(_, a) => self.collect_call_facts_expr(fidx, a),
                IrTableField::Indexed(k, v) => {
                    self.collect_call_facts_expr(fidx, k);
                    self.collect_call_facts_expr(fidx, v);
                }
            }),
            _ => {}
        }
    }

    fn collect_call_facts_call(&mut self, fidx: usize, call: &IrCall) {
        self.record_final_call_fact(fidx, call);
        self.collect_call_facts_expr(fidx, &call.callee);
        call.args.iter().for_each(|a| self.collect_call_facts_expr(fidx, a));
    }

    fn record_final_call_fact(&mut self, fidx: usize, call: &IrCall) {
        let id = call.id as usize;
        if id >= self.call_mono_target.len() {
            return;
        }
        let (ct, cs) = self.peek_expr_type_sites(fidx, &call.callee);
        if let Some(m) = call.method {
            self.record_site_dispatch_fact(id, cs, ct, m, true);
            return;
        }
        if let ValType::Fn(Some(fid)) = ct {
            self.set_direct_call_fact(id, fid);
            return;
        }
        if let IrExpr::Field { table, key } = &*call.callee {
            let (rt, rs) = self.peek_expr_type_sites(fidx, table);
            self.record_site_dispatch_fact(id, rs, rt, *key, false);
            return;
        }
        if matches!(ct, ValType::Fn(_)) {
            let cfns = self.peek_expr_fns(fidx, &call.callee);
            if !cfns.is_mixed() && cfns.has_any_fn() {
                self.call_ret_types[id] = self.join_fn_mask_returns(cfns).0;
                if let Some(fid) = cfns.single_fn() {
                    self.set_direct_call_fact(id, fid);
                }
            }
        }
    }

    fn set_direct_call_fact(&mut self, id: usize, fid: FuncId) {
        self.call_mono_target[id] = Some(fid);
        self.call_direct_no_pic[id] = true;
        self.call_all_sites_mono[id] = true;
        self.call_ret_types[id] = self.func_returns[fid.0 as usize];
    }

    fn record_site_dispatch_fact(&mut self, id: usize, rs: SiteMask, rt: ValType, key: StrId, is_colon: bool) {
        if let SiteMethodLookup::Found(fm) = self.resolve_site_method_fns(rs, key) {
            self.call_ret_types[id] = self.join_fn_mask_returns(fm).0;
            if let Some(fid) = fm.single_fn()
                && self.methods_sound()
            {
                self.call_mono_target[id] = Some(fid);
                let all_mono = !self.has_nil_setmetatable
                    && !rs.is_mixed()
                    && rs.has_any_site()
                    && rs.iter_sites().all(|si| {
                        let single = SiteMask::single(TableSiteId(si as u32));
                        matches!(self.resolve_site_method_fns(single, key), SiteMethodLookup::Found(sf) if sf.single_fn() == Some(fid))
                    });
                self.call_all_sites_mono[id] = all_mono;
                let bad_rt = matches!(rt, ValType::Nil | ValType::Any | ValType::Unknown)
                    || (is_colon && matches!(rt, ValType::Struct(_, true)));
                self.call_direct_no_pic[id] = all_mono && !rs.has_nil() && !bad_rt;
            }
        } else if self.methods_sound()
            && let MethodState::One(fid) = self.method_targets[key.0 as usize]
        {
            self.call_mono_target[id] = Some(fid);
            self.call_ret_types[id] = self.func_returns[fid.0 as usize];
        }
    }
}
