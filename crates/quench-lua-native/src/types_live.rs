//! Dynamic live-function reachability tracking during fixpoint type analysis.

use crate::hir::*;
use crate::types::{Analyzer, MethodState};
use crate::types_lattice::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ClosureUse {
    Unseen,
    OnlyKey(StrId),
    Escaped,
}

impl ClosureUse {
    pub(crate) fn join_key(self, key: StrId) -> Self {
        match self {
            Self::Unseen => Self::OnlyKey(key),
            Self::OnlyKey(prev) if prev == key => self,
            Self::OnlyKey(_) | Self::Escaped => Self::Escaped,
        }
    }
}

impl<'a> Analyzer<'a> {
    pub(crate) fn mark_func_live(&mut self, fid: FuncId) -> bool {
        let idx = fid.0 as usize;
        if let Some(slot) = self.func_live.get_mut(idx)
            && !*slot
        {
            *slot = true;
            return true;
        }
        false
    }

    pub(crate) fn record_fallback_call(&mut self, call: &IrCall, ct: ValType) -> bool {
        if let Some(m) = call.method {
            return self.record_fallback_method_key(m);
        }
        if let IrExpr::Field { key, .. } = &*call.callee {
            return self.record_fallback_method_key(*key);
        }
        if ct == ValType::Unknown && !self.allow_pending_fallback {
            self.saw_pending_call = true;
            return false;
        }
        self.any_dynamic_call_fallback = true;
        false
    }

    fn record_fallback_method_key(&mut self, key: StrId) -> bool {
        let ki = key.0 as usize;
        if let Some(slot) = self.fallback_method_keys.get_mut(ki) {
            *slot = true;
        }
        let mut changed = false;
        let cands = self.method_candidates[ki].clone();
        for fid in cands {
            changed |= self.mark_func_live(fid);
        }
        if self.method_targets[ki] == MethodState::Impure || !self.methods_sound_active {
            self.any_dynamic_call_fallback = true;
        }
        changed
    }

    pub(crate) fn record_pcall_live(&mut self, fidx: usize, args: &[IrExpr], ct0: Option<ValType>) -> bool {
        let Some(arg0) = args.first() else {
            return false;
        };
        if let Some(ValType::Builtin(_)) = ct0 {
            return false;
        }
        if let Some(ValType::Fn(Some(fid))) = ct0 {
            return self.mark_func_live(fid);
        }
        let fns = self.peek_expr_fns(fidx, arg0);
        if !fns.is_mixed() && fns.has_any_fn() {
            let mut changed = false;
            for fi in fns.iter_fns() {
                changed |= self.mark_func_live(FuncId(fi as u32));
            }
            return changed;
        }
        if ct0 == Some(ValType::Unknown) && !self.allow_pending_fallback {
            self.saw_pending_call = true;
            return false;
        }
        self.any_dynamic_call_fallback = true;
        false
    }

    pub(crate) fn record_for_in_live(&mut self, fidx: usize, iters: &[IrExpr]) -> bool {
        let Some(first) = iters.first() else {
            return false;
        };
        let (it, _) = self.peek_expr_type_sites(fidx, first);
        if matches!(it, ValType::Builtin(BuiltinFn::Pairs | BuiltinFn::Ipairs | BuiltinFn::Next)) {
            return false;
        }
        if let IrExpr::Call(c) = first
            && c.method.is_none()
            && matches!(&*c.callee, IrExpr::BuiltinFn(BuiltinFn::Pairs | BuiltinFn::Ipairs))
        {
            return false;
        }
        if let ValType::Fn(Some(fid)) = it {
            return self.mark_func_live(fid);
        }
        let fns = self.peek_expr_fns(fidx, first);
        if !fns.is_mixed() && fns.has_any_fn() {
            let mut changed = false;
            for fi in fns.iter_fns() {
                changed |= self.mark_func_live(FuncId(fi as u32));
            }
            return changed;
        }
        self.any_dynamic_call_fallback = true;
        false
    }

    pub(crate) fn propagate_dynamic_live(&mut self) -> bool {
        let mut changed = false;
        for fi in 0..self.prog.funcs.len() {
            if !self.closure_seen_live[fi] || self.func_live[fi] {
                continue;
            }
            let live = if let Some(k) = self.method_only_key[fi]
                && !self.field_value_escapes[k.0 as usize]
                && self.method_reads_sound()
            {
                self.fallback_method_keys[k.0 as usize]
            } else {
                self.any_dynamic_call_fallback || self.has_fn_index_metamethod
            };
            if live {
                self.func_live[fi] = true;
                changed = true;
            }
        }
        changed
    }

    pub(crate) fn compute_component_key_freq(&self, comps: &[Vec<usize>], nstr: usize) -> Vec<usize> {
        let mut freq = vec![0_usize; nstr];
        for comp in comps {
            let mut seen = vec![false; nstr];
            for &si in comp {
                for w in &self.site_field_writes[si] {
                    let ki = w.key.0 as usize;
                    if !seen[ki] {
                        seen[ki] = true;
                        freq[ki] += 1;
                    }
                }
            }
        }
        freq
    }

    pub(crate) fn compute_shared_struct_fields(&mut self) {
        let nstr = self.prog.strings.len();
        self.shared_struct_field = vec![None; nstr];
        if self.struct_shapes.is_empty() || self.unknown_meta_site || self.unknown_dyn_str_write {
            return;
        }
        let mut cand: Vec<Option<(u64, u16, u8, ValType)>> = vec![None; nstr];
        let mut bad = vec![false; nstr];
        for shape in &self.struct_shapes {
            for fi in &shape.fields {
                let ki = fi.key.0 as usize;
                if bad[ki] || shape.shape_id as usize >= 64 || self.meta_defined_keys[ki] {
                    bad[ki] = true;
                    continue;
                }
                let bit = 1_u64 << shape.shape_id;
                match &mut cand[ki] {
                    None => cand[ki] = Some((bit, fi.offset, fi.kind, fi.val_ty)),
                    Some((mask, off, kind, ty)) if *off == fi.offset && *kind == fi.kind => {
                        *mask |= bit;
                        *ty = ty.join(fi.val_ty);
                    }
                    Some(_) => bad[ki] = true,
                }
            }
        }
        for ki in 0..nstr {
            if !bad[ki] {
                self.shared_struct_field[ki] = cand[ki];
            }
        }
    }

    pub(crate) fn push_non_nil_narrow(&mut self, fidx: usize, cond: &IrExpr, allow_global: bool) -> Vec<NarrowSaved> {
        let mut locals = Vec::new();
        let mut globals = Vec::new();
        collect_non_nil_targets(cond, &mut locals, &mut globals);
        let f = &self.prog.funcs[fidx];
        let mut saved = Vec::new();
        for li in locals {
            if li < f.num_locals
                && f.local_reassigned[li] == 0
                && f.local_captures[li] == CaptureKind::None
                && !saved.iter().any(|s| matches!(s, NarrowSaved::Local(p, ..) if *p == li))
            {
                let old_ty = self.local_types[fidx][li];
                let old_sites = self.local_sites[fidx][li];
                let nty = narrow_non_nil_ty(old_ty);
                let ns = old_sites.without_nil();
                if nty != old_ty || ns != old_sites {
                    self.local_types[fidx][li] = nty;
                    self.local_sites[fidx][li] = ns;
                    saved.push(NarrowSaved::Local(li, old_ty, old_sites));
                }
            }
        }
        if allow_global {
            for gi in globals {
                if gi < self.global_types.len()
                    && !saved.iter().any(|s| matches!(s, NarrowSaved::Global(p, ..) if *p == gi))
                {
                    let old_ty = self.global_types[gi];
                    let old_sites = self.global_sites[gi];
                    let nty = narrow_non_nil_ty(old_ty);
                    let ns = old_sites.without_nil();
                    if nty != old_ty || ns != old_sites {
                        self.global_types[gi] = nty;
                        self.global_sites[gi] = ns;
                        saved.push(NarrowSaved::Global(gi, old_ty, old_sites));
                    }
                }
            }
        }
        saved
    }

    pub(crate) fn pop_non_nil_narrow(&mut self, fidx: usize, saved: Vec<NarrowSaved>) {
        for entry in saved {
            match entry {
                NarrowSaved::Local(li, old_ty, old_sites) => {
                    self.local_types[fidx][li] = old_ty.join(self.local_types[fidx][li]);
                    self.local_sites[fidx][li] = old_sites.union(self.local_sites[fidx][li]);
                }
                NarrowSaved::Global(gi, old_ty, old_sites) => {
                    self.global_types[gi] = old_ty.join(self.global_types[gi]);
                    self.global_sites[gi] = old_sites.union(self.global_sites[gi]);
                }
            }
        }
    }
}

pub(crate) enum NarrowSaved {
    Local(usize, ValType, SiteMask),
    Global(usize, ValType, SiteMask),
}

fn narrow_non_nil_ty(ty: ValType) -> ValType {
    match ty {
        ValType::IntOrNil => ValType::Int,
        ValType::Struct(sid, true) => ValType::Struct(sid, false),
        ValType::Arr(k, true, len, eid) => ValType::Arr(k, false, len, eid),
        ValType::SizedArr(sk, true, eid) => ValType::SizedArr(sk, false, eid),
        other => other,
    }
}

fn collect_non_nil_targets(cond: &IrExpr, locals: &mut Vec<usize>, globals: &mut Vec<usize>) {
    match cond {
        IrExpr::Local(l) => locals.push(l.0 as usize),
        IrExpr::Global(g) => globals.push(g.0 as usize),
        IrExpr::Binary { op: quench_lua::ast::BinOp::And, left, right } => {
            collect_non_nil_targets(left, locals, globals);
            collect_non_nil_targets(right, locals, globals);
        }
        IrExpr::Binary { op: quench_lua::ast::BinOp::Ne, left, right } => match (&**left, &**right) {
            (IrExpr::Local(l), IrExpr::Nil) | (IrExpr::Nil, IrExpr::Local(l)) => locals.push(l.0 as usize),
            (IrExpr::Global(g), IrExpr::Nil) | (IrExpr::Nil, IrExpr::Global(g)) => globals.push(g.0 as usize),
            _ => {}
        },
        _ => {}
    }
}

pub(crate) fn block_is_pure_no_assign(b: &IrBlock) -> bool {
    b.stmts.iter().all(|s| match s {
        IrStmt::Return(vs) => vs.iter().all(expr_is_pure_no_call),
        IrStmt::Do(ib) => block_is_pure_no_assign(ib),
        IrStmt::If { branches, else_block } => {
            branches.iter().all(|(c, ib)| expr_is_pure_no_call(c) && block_is_pure_no_assign(ib))
                && else_block.as_ref().is_none_or(block_is_pure_no_assign)
        }
        _ => false,
    })
}

pub(crate) fn expr_is_pure_no_call(e: &IrExpr) -> bool {
    match e {
        IrExpr::Call(_) => false,
        IrExpr::Unary { expr, .. } | IrExpr::Field { table: expr, .. } => expr_is_pure_no_call(expr),
        IrExpr::Binary { left, right, .. } | IrExpr::Index { table: left, key: right } => {
            expr_is_pure_no_call(left) && expr_is_pure_no_call(right)
        }
        IrExpr::Table { fields, .. } => fields.iter().all(|f| match f {
            IrTableField::Positional(a) | IrTableField::Named(_, a) => expr_is_pure_no_call(a),
            IrTableField::Indexed(k, v) => expr_is_pure_no_call(k) && expr_is_pure_no_call(v),
        }),
        _ => true,
    }
}
