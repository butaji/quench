//! Interprocedural type, 256-site packed-array, method candidate, and whole-program fact inference.

use quench_lua::ast::{BinOp, UnOp};

use crate::hir::*;
use crate::types_lattice::*;

pub use crate::types_lattice::{ProgramFacts, SiteMask, ValType};

const MAX_FIXPOINT_ITERS: usize = 64;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum MethodState {
    Unseen,
    One(FuncId),
    MultiClosure,
    Impure,
}

#[derive(Clone, Copy)]
pub(crate) enum CallTargets {
    One(FuncId),
    MethodKey(usize),
}

pub(crate) struct Analyzer<'a> {
    pub(crate) prog: &'a ProgramHir,
    pub(crate) local_types: Vec<Vec<ValType>>,
    pub(crate) local_sites: Vec<Vec<SiteMask>>,
    pub(crate) local_fns: Vec<Vec<FnMask>>,
    pub(crate) global_types: Vec<ValType>,
    pub(crate) global_sites: Vec<SiteMask>,
    pub(crate) global_fns: Vec<FnMask>,
    pub(crate) field_types: Vec<ValType>,
    pub(crate) field_sites: Vec<SiteMask>,
    pub(crate) field_fns: Vec<FnMask>,
    pub(crate) func_returns: Vec<ValType>,
    pub(crate) return_sites: Vec<SiteMask>,
    pub(crate) return_fns: Vec<FnMask>,
    pub(crate) site_eligible: Vec<u8>,
    pub(crate) site_has_int_index: Vec<bool>,
    pub(crate) site_bad_escape: Vec<bool>,
    pub(crate) site_struct_bad_escape: Vec<bool>,
    pub(crate) uses_table_only_builtin: bool,
    pub(crate) site_elem_types: Vec<ValType>,
    pub(crate) site_elem_sites: Vec<SiteMask>,
    pub(crate) site_arr_elem_id: Vec<u16>,
    pub(crate) site_sized_key: Vec<Option<StrId>>,
    pub(crate) arr_elem_types: Vec<ValType>,
    pub(crate) site_field_writes: Vec<Vec<crate::types_arrays::SiteFieldWrite>>,
    pub(crate) unknown_field_write_keys: Vec<bool>,
    pub(crate) site_struct_shape: Vec<Option<u16>>,
    pub(crate) struct_shapes: Vec<StructShapeInfo>,
    pub(crate) meta_defined_keys: Vec<bool>,
    pub(crate) method_targets: Vec<MethodState>,
    pub(crate) method_candidates: Vec<Vec<FuncId>>,
    pub(crate) site_uses_len: Vec<bool>,
    pub(crate) unknown_len_site: bool,
    pub(crate) uses_getmetatable: bool,
    pub(crate) has_fn_index_metamethod: bool,
    pub(crate) meta_related_sites: SiteMask,
    pub(crate) meta_target_sites: SiteMask,
    pub(crate) meta_arg0_sites: SiteMask,
    pub(crate) unknown_meta_site: bool,
    pub(crate) dyn_str_write_sites: SiteMask,
    pub(crate) unknown_dyn_str_write: bool,
    pub(crate) dyn_str_read_sites: SiteMask,
    pub(crate) unknown_dyn_str_read: bool,
    pub(crate) method_recv_sites: SiteMask,
    pub(crate) methods_sound_active: bool,
    pub(crate) index_str_id: Option<StrId>,
    pub(crate) field_value_escapes: Vec<bool>,
    pub(crate) local_value_escapes: Vec<Vec<bool>>,
    pub(crate) func_reachable: Vec<bool>,
    pub(crate) func_escapes: Vec<bool>,
    pub(crate) func_needs_closure: Vec<bool>,
    pub(crate) func_may_alloc: Vec<bool>,
    pub(crate) func_called_multi_ret: Vec<bool>,
    pub(crate) arg_int_only: bool,
    pub(crate) arg_table_mutated: bool,
    pub(crate) site_mt_sites: Vec<SiteMask>,
    pub(crate) site_index_targets: Vec<SiteMask>,
    pub(crate) site_field_fns: Vec<Vec<(StrId, FnMask)>>,
    pub(crate) has_nil_setmetatable: bool,
    pub(crate) pass_num: usize,
    pub(crate) saw_pending_call: bool,
    pub(crate) allow_pending_fallback: bool,
    pub(crate) call_mono_target: Vec<Option<FuncId>>,
    pub(crate) call_direct_no_pic: Vec<bool>,
    pub(crate) call_all_sites_mono: Vec<bool>,
    pub(crate) call_ret_types: Vec<ValType>,
    pub(crate) func_live: Vec<bool>,
    pub(crate) closure_seen_live: Vec<bool>,
    pub(crate) closure_uses: Vec<crate::types_live::ClosureUse>,
    pub(crate) method_only_key: Vec<Option<StrId>>,
    pub(crate) fallback_method_keys: Vec<bool>,
    pub(crate) any_dynamic_call_fallback: bool,
    pub(crate) shared_struct_field: Vec<Option<(u64, u16, u8, ValType)>>,
}

pub fn analyze(prog: &ProgramHir, arg_int_only: bool) -> ProgramFacts {
    let mut a = Analyzer::new(prog, arg_int_only);
    a.prescan_sites_and_methods();
    a.run_fixpoint();
    a.func_reachable = a.func_live.clone();
    a.detect_sized_arr_sites();
    let arr_kinds = a.compute_site_arr_kinds();
    a.compute_arr_elem_groups(&arr_kinds);
    a.promote_packed_arrays();
    a.run_fixpoint();
    a.func_reachable = a.func_live.clone();
    a.verify_sized_arr_field_uses();
    a.promote_packed_arrays();
    a.run_fixpoint();
    a.func_reachable = a.func_live.clone();
    a.detect_and_promote_structs();
    for _ in 0..2 {
        a.promote_packed_arrays();
        a.refresh_struct_field_types();
        a.promote_struct_types();
        a.run_fixpoint();
        a.func_reachable = a.func_live.clone();
    }
    a.refresh_struct_field_types();
    a.compute_shared_struct_fields();
    a.finalize_call_site_facts();
    a.compute_post_fixpoint_facts();
    a.finish()
}

impl<'a> Analyzer<'a> {
    fn new(prog: &'a ProgramHir, arg_int_only: bool) -> Self {
        let local_types = prog.funcs.iter().map(|f| vec![ValType::Unknown; f.num_locals]).collect();
        let local_sites = prog.funcs.iter().map(|f| vec![SiteMask::EMPTY; f.num_locals]).collect();
        let local_fns = prog.funcs.iter().map(|f| vec![FnMask::EMPTY; f.num_locals]).collect();
        let local_value_escapes = prog.funcs.iter().map(|f| vec![false; f.num_locals]).collect();
        let nstr = prog.strings.len();
        let nfn = prog.funcs.len();
        let ns = prog.num_table_sites;
        let index_str_id = prog.strings.iter().position(|s| s == b"__index").map(|i| StrId(i as u32));
        Self {
            prog,
            local_types,
            local_sites,
            local_fns,
            global_types: vec![ValType::Unknown; prog.num_globals],
            global_sites: vec![SiteMask::EMPTY; prog.num_globals],
            global_fns: vec![FnMask::EMPTY; prog.num_globals],
            field_types: vec![ValType::Unknown; nstr],
            field_sites: vec![SiteMask::EMPTY; nstr],
            field_fns: vec![FnMask::EMPTY; nstr],
            func_returns: vec![ValType::Unknown; nfn],
            return_sites: vec![SiteMask::EMPTY; nfn],
            return_fns: vec![FnMask::EMPTY; nfn],
            site_eligible: vec![1; ns],
            site_has_int_index: vec![false; ns],
            site_bad_escape: vec![false; ns],
            site_struct_bad_escape: vec![false; ns],
            uses_table_only_builtin: false,
            site_elem_types: vec![ValType::Unknown; ns],
            site_elem_sites: vec![SiteMask::EMPTY; ns],
            site_arr_elem_id: vec![0; ns],
            site_sized_key: vec![None; ns],
            arr_elem_types: vec![ValType::Any],
            site_field_writes: vec![Vec::new(); ns],
            unknown_field_write_keys: vec![false; nstr],
            site_struct_shape: vec![None; ns],
            struct_shapes: Vec::new(),
            meta_defined_keys: vec![false; nstr],
            method_targets: vec![MethodState::Unseen; nstr],
            method_candidates: vec![Vec::new(); nstr],
            site_uses_len: vec![false; ns],
            unknown_len_site: false,
            uses_getmetatable: false,
            has_fn_index_metamethod: false,
            meta_related_sites: SiteMask::EMPTY,
            meta_target_sites: SiteMask::EMPTY,
            meta_arg0_sites: SiteMask::EMPTY,
            unknown_meta_site: false,
            dyn_str_write_sites: SiteMask::EMPTY,
            unknown_dyn_str_write: false,
            dyn_str_read_sites: SiteMask::EMPTY,
            unknown_dyn_str_read: false,
            method_recv_sites: SiteMask::EMPTY,
            methods_sound_active: true,
            index_str_id,
            field_value_escapes: vec![false; nstr],
            local_value_escapes,
            func_reachable: vec![false; nfn],
            func_escapes: vec![false; nfn],
            func_needs_closure: vec![false; nfn],
            func_may_alloc: vec![false; nfn],
            func_called_multi_ret: vec![false; nfn],
            arg_int_only,
            arg_table_mutated: false,
            site_mt_sites: vec![SiteMask::EMPTY; ns],
            site_index_targets: vec![SiteMask::EMPTY; ns],
            site_field_fns: vec![Vec::new(); ns],
            has_nil_setmetatable: false,
            pass_num: 0,
            saw_pending_call: false,
            allow_pending_fallback: false,
            call_mono_target: vec![None; prog.num_calls],
            call_direct_no_pic: vec![false; prog.num_calls],
            call_all_sites_mono: vec![false; prog.num_calls],
            call_ret_types: vec![ValType::Unknown; prog.num_calls],
            func_live: {
                let mut v = vec![false; nfn];
                if !v.is_empty() {
                    v[0] = true;
                }
                v
            },
            closure_seen_live: vec![false; nfn],
            closure_uses: vec![crate::types_live::ClosureUse::Unseen; nfn],
            method_only_key: vec![None; nfn],
            fallback_method_keys: vec![false; nstr],
            any_dynamic_call_fallback: false,
            shared_struct_field: vec![None; nstr],
        }
    }

    fn run_fixpoint(&mut self) {
        self.allow_pending_fallback = false;
        for _ in 0..MAX_FIXPOINT_ITERS {
            self.saw_pending_call = false;
            let mut changed = self.run_pass();
            self.pass_num += 1;
            self.refresh_struct_field_types();
            let now_sound = self.methods_sound();
            if !now_sound && self.methods_sound_active {
                self.methods_sound_active = false;
                changed = true;
            }
            if !changed {
                if self.saw_pending_call && !self.allow_pending_fallback {
                    self.allow_pending_fallback = true;
                    continue;
                }
                break;
            }
        }
    }

    pub(crate) fn methods_sound(&self) -> bool {
        !self.unknown_dyn_str_write
            && !self.dyn_str_write_sites.overlaps(self.meta_related_sites)
            && !self.dyn_str_write_sites.overlaps(self.method_recv_sites)
            && !(self.unknown_meta_site && self.dyn_str_write_sites.has_any_site())
    }

    pub(crate) fn method_reads_sound(&self) -> bool {
        !self.unknown_dyn_str_read
            && !self.dyn_str_read_sites.overlaps(self.meta_related_sites)
            && !self.dyn_str_read_sites.overlaps(self.method_recv_sites)
            && !(self.unknown_meta_site && self.dyn_str_read_sites.has_any_site())
    }

    fn finish(mut self) -> ProgramFacts {
        let sound = self.methods_sound();
        let mut immutable_methods = vec![0_u8; self.method_targets.len()];
        let mut single_method_target = vec![None; self.method_targets.len()];
        for (idx, st) in self.method_targets.iter().enumerate() {
            if sound {
                match *st {
                    MethodState::One(fid) => {
                        immutable_methods[idx] = 1;
                        single_method_target[idx] = Some(fid);
                    }
                    MethodState::MultiClosure => immutable_methods[idx] = 1,
                    MethodState::Unseen | MethodState::Impure => {}
                }
            }
        }
        if self.unknown_len_site {
            self.site_uses_len.fill(true);
            for row in &mut self.local_types {
                row.iter_mut().for_each(force_arr_track_len);
            }
            self.field_types.iter_mut().for_each(force_arr_track_len);
            self.global_types.iter_mut().for_each(force_arr_track_len);
            self.func_returns.iter_mut().for_each(force_arr_track_len);
            self.call_ret_types.iter_mut().for_each(force_arr_track_len);
        }
        self.normalize_unknown_types();
        let site_arr_kind = self.compute_site_arr_kinds();
        ProgramFacts {
            local_types: self.local_types,
            func_returns: self.func_returns,
            global_types: self.global_types,
            field_types: self.field_types,
            site_arr_kind,
            site_arr_elem_id: self.site_arr_elem_id,
            site_sized_key: self.site_sized_key,
            arr_elem_types: self.arr_elem_types,
            site_struct_shape: self.site_struct_shape,
            struct_shapes: self.struct_shapes,
            meta_defined_keys: self.meta_defined_keys,
            site_uses_len: self.site_uses_len,
            immutable_methods,
            single_method_target,
            func_may_alloc: self.func_may_alloc,
            func_escapes: self.func_escapes,
            func_needs_closure: self.func_needs_closure,
            func_called_multi_ret: self.func_called_multi_ret,
            func_reachable: self.func_reachable,
            uses_getmetatable: self.uses_getmetatable,
            has_fn_index_metamethod: self.has_fn_index_metamethod,
            call_mono_target: self.call_mono_target,
            call_direct_no_pic: self.call_direct_no_pic,
            call_all_sites_mono: self.call_all_sites_mono,
            call_ret_types: self.call_ret_types,
            shared_struct_field: self.shared_struct_field,
        }
    }

    fn normalize_unknown_types(&mut self) {
        let norm = |ty: &mut ValType| {
            if *ty == ValType::Unknown {
                *ty = ValType::Any;
            }
        };
        self.local_types.iter_mut().for_each(|row| row.iter_mut().for_each(norm));
        self.func_returns.iter_mut().for_each(norm);
        self.global_types.iter_mut().for_each(norm);
        self.field_types.iter_mut().for_each(norm);
        self.arr_elem_types.iter_mut().for_each(norm);
        self.call_ret_types.iter_mut().for_each(norm);
        self.struct_shapes
            .iter_mut()
            .for_each(|s| s.fields.iter_mut().for_each(|f| norm(&mut f.val_ty)));
    }

    pub(crate) fn compute_site_arr_kinds(&self) -> Vec<Option<u16>> {
        (0..self.prog.num_table_sites)
            .map(|i| {
                (self.site_eligible[i] != 0 && self.site_has_int_index[i])
                    .then(|| arr_kind_for_elem(self.site_elem_types[i]))
                    .flatten()
            })
            .collect()
    }

    pub(crate) fn promote_packed_arrays(&mut self) {
        let kinds = self.compute_site_arr_kinds();
        let len_flags = if self.unknown_len_site {
            vec![true; self.site_uses_len.len()]
        } else {
            self.site_uses_len.clone()
        };
        for si in 0..self.prog.num_table_sites {
            if let Some(ty) = packed_type_for_sites(
                self.site_elem_sites[si],
                &kinds,
                &len_flags,
                &self.site_arr_elem_id,
                &self.site_sized_key,
            ) {
                self.site_elem_types[si] = with_maybe_nil_arr(ty);
            } else if matches!(self.site_elem_types[si], ValType::SizedArr(..)) {
                self.site_elem_types[si] = ValType::Table;
            }
        }
        self.compute_arr_elem_groups(&kinds);
        for (fi, f) in self.prog.funcs.iter().enumerate() {
            for li in 0..f.num_locals {
                update_arr_slot(
                    &mut self.local_types[fi][li],
                    self.local_sites[fi][li],
                    false,
                    &kinds,
                    &len_flags,
                    &self.site_arr_elem_id,
                    &self.site_sized_key,
                );
            }
        }
        for si in 0..self.prog.strings.len() {
            update_arr_slot(
                &mut self.field_types[si],
                self.field_sites[si],
                true,
                &kinds,
                &len_flags,
                &self.site_arr_elem_id,
                &self.site_sized_key,
            );
        }
        for gi in 0..self.prog.num_globals {
            update_arr_slot(
                &mut self.global_types[gi],
                self.global_sites[gi],
                true,
                &kinds,
                &len_flags,
                &self.site_arr_elem_id,
                &self.site_sized_key,
            );
        }
        for fi in 0..self.prog.funcs.len() {
            update_arr_slot(
                &mut self.func_returns[fi],
                self.return_sites[fi],
                false,
                &kinds,
                &len_flags,
                &self.site_arr_elem_id,
                &self.site_sized_key,
            );
        }
    }

    fn reset_soundness_masks(&mut self) {
        self.site_uses_len.fill(false);
        self.unknown_len_site = false;
        self.has_fn_index_metamethod = false;
        self.meta_related_sites = SiteMask::EMPTY;
        self.meta_target_sites = SiteMask::EMPTY;
        self.meta_arg0_sites = SiteMask::EMPTY;
        self.unknown_meta_site = false;
        self.dyn_str_write_sites = SiteMask::EMPTY;
        self.unknown_dyn_str_write = false;
        self.dyn_str_read_sites = SiteMask::EMPTY;
        self.unknown_dyn_str_read = false;
        self.method_recv_sites = SiteMask::EMPTY;
        for row in &mut self.site_field_writes {
            row.clear();
        }
        self.unknown_field_write_keys.fill(false);
        self.fallback_method_keys.fill(false);
        self.any_dynamic_call_fallback = false;
        self.uses_table_only_builtin = false;
    }

    fn run_pass(&mut self) -> bool {
        self.reset_soundness_masks();
        let mut changed = false;
        for fidx in 0..self.prog.funcs.len() {
            if !self.func_live[fidx] {
                continue;
            }
            changed |= self.visit_block(fidx, &self.prog.funcs[fidx].body);
            if !block_always_returns(&self.prog.funcs[fidx].body) {
                changed |= join_val(&mut self.func_returns[fidx], ValType::Nil);
                let next_sites = self.return_sites[fidx].with_nil();
                if next_sites != self.return_sites[fidx] {
                    self.return_sites[fidx] = next_sites;
                    changed = true;
                }
            }
        }
        changed | self.propagate_dynamic_live()
    }

    fn visit_block(&mut self, fidx: usize, block: &IrBlock) -> bool {
        let mut changed = false;
        for stmt in &block.stmts {
            changed |= self.visit_stmt(fidx, stmt);
        }
        changed
    }

    fn visit_stmt(&mut self, fidx: usize, stmt: &IrStmt) -> bool {
        match stmt {
            IrStmt::Do(b) => self.visit_block(fidx, b),
            IrStmt::Assign { targets, values } => self.visit_assign(fidx, targets, values),
            IrStmt::Local { locals, values } => self.visit_local_init(fidx, locals, values),
            IrStmt::Call(call) => self.visit_call(fidx, call).2,
            IrStmt::Return(vals) => self.visit_return(fidx, vals),
            _ => self.visit_stmt_control(fidx, stmt),
        }
    }

    fn visit_stmt_control(&mut self, fidx: usize, stmt: &IrStmt) -> bool {
        let mut changed = false;
        match stmt {
            IrStmt::If { branches, else_block } => {
                branches.iter().for_each(|(c, b)| {
                    changed |= self.eval_expr(fidx, c).2;
                    let allow_g = crate::types_live::block_is_pure_no_assign(b);
                    let saved = self.push_non_nil_narrow(fidx, c, allow_g);
                    changed |= self.visit_block(fidx, b);
                    self.pop_non_nil_narrow(fidx, saved);
                });
                if let Some(b) = else_block {
                    changed |= self.visit_block(fidx, b);
                }
            }
            IrStmt::While { cond, body } | IrStmt::Repeat { body, cond } => {
                changed |= self.eval_expr(fidx, cond).2 | self.visit_block(fidx, body);
            }
            IrStmt::ForNum { var, start, stop, step, body } => {
                changed |= self.visit_for_num(fidx, *var, start, stop, step.as_ref(), body);
            }
            IrStmt::ForIn { vars, iters, body } => {
                iters.iter().for_each(|e| changed |= self.eval_expr(fidx, e).2);
                changed |= self.record_for_in_live(fidx, iters);
                vars.iter().for_each(|v| changed |= join_val(&mut self.local_types[fidx][v.0 as usize], ValType::Any));
                changed |= self.visit_block(fidx, body);
            }
            _ => {}
        }
        changed
    }

    fn visit_for_num(
        &mut self,
        fidx: usize,
        var: LocalId,
        start: &IrExpr,
        stop: &IrExpr,
        step: Option<&IrExpr>,
        body: &IrBlock,
    ) -> bool {
        let (st, _, mut ch) = self.eval_expr(fidx, start);
        let (_, _, ch2) = self.eval_expr(fidx, stop);
        let step_ty = step.map_or(ValType::Int, |s| {
            let (ty, _, c) = self.eval_expr(fidx, s);
            ch |= c;
            ty
        });
        let var_ty = if st == ValType::Unknown || step_ty == ValType::Unknown {
            ValType::Unknown
        } else if st == ValType::Int && step_ty == ValType::Int {
            ValType::Int
        } else {
            ValType::Any
        };
        ch |= join_val(&mut self.local_types[fidx][var.0 as usize], var_ty);
        ch | ch2 | self.visit_block(fidx, body)
    }

    fn visit_local_init(&mut self, fidx: usize, locals: &[LocalId], values: &[IrExpr]) -> bool {
        let mut changed = false;
        let evals: Vec<_> = values.iter().map(|e| self.eval_expr(fidx, e)).collect();
        let val_fns: Vec<_> = values.iter().map(|e| self.peek_expr_fns(fidx, e)).collect();
        changed |= evals.iter().any(|(_, _, c)| *c);
        let is_multi_call = values.len() == 1 && locals.len() > 1 && values[0].is_call();
        for (i, lid) in locals.iter().enumerate() {
            let (ty, sites, fns) = if is_multi_call && i > 0 {
                (ValType::Any, SiteMask::EMPTY, FnMask::MIXED)
            } else {
                let (t, s, _) = evals.get(i).copied().unwrap_or((ValType::Nil, SiteMask::NIL, false));
                let f = val_fns.get(i).copied().unwrap_or(FnMask::EMPTY);
                (t, s, f)
            };
            let li = lid.0 as usize;
            changed |= join_val(&mut self.local_types[fidx][li], ty);
            changed |= join_site(&mut self.local_sites[fidx][li], sites, ty);
            changed |= join_fn(&mut self.local_fns[fidx][li], fns, ty);
        }
        changed
    }

    fn visit_assign(&mut self, fidx: usize, targets: &[IrLValue], values: &[IrExpr]) -> bool {
        let evals: Vec<_> = values.iter().map(|e| self.eval_expr(fidx, e)).collect();
        let val_fns: Vec<_> = values.iter().map(|e| self.peek_expr_fns(fidx, e)).collect();
        let mut changed = evals.iter().any(|(_, _, c)| *c);
        let is_multi_call = values.len() == 1 && targets.len() > 1 && values[0].is_call();
        for (i, lv) in targets.iter().enumerate() {
            let (ty, sites, fns) = if is_multi_call && i > 0 {
                (ValType::Any, SiteMask::EMPTY, FnMask::MIXED)
            } else {
                let (t, s, _) = evals.get(i).copied().unwrap_or((ValType::Nil, SiteMask::NIL, false));
                let f = val_fns.get(i).copied().unwrap_or(FnMask::EMPTY);
                (t, s, f)
            };
            changed |= self.assign_lvalue(fidx, lv, ty, sites, fns);
        }
        changed
    }

    fn assign_lvalue(&mut self, fidx: usize, lv: &IrLValue, ty: ValType, sites: SiteMask, fns: FnMask) -> bool {
        match lv {
            IrLValue::Local(lid) => {
                let li = lid.0 as usize;
                join_val(&mut self.local_types[fidx][li], ty)
                    | join_site(&mut self.local_sites[fidx][li], sites, ty)
                    | join_fn(&mut self.local_fns[fidx][li], fns, ty)
            }
            IrLValue::Global(gid) => {
                let gi = gid.0 as usize;
                join_val(&mut self.global_types[gi], ty)
                    | join_site(&mut self.global_sites[gi], sites, ty)
                    | join_fn(&mut self.global_fns[gi], fns, ty)
            }
            IrLValue::Field { table, key } => self.assign_field_lvalue(fidx, table, *key, ty, sites, fns),
            IrLValue::Index { table, key } => self.assign_index(fidx, table, key, ty, sites),
            IrLValue::Upval(uid, _) => self.assign_upval_target(fidx, *uid, ty, sites, fns),
        }
    }

    fn assign_field_lvalue(
        &mut self,
        fidx: usize,
        table: &IrExpr,
        key: StrId,
        ty: ValType,
        sites: SiteMask,
        fns: FnMask,
    ) -> bool {
        let (tt, ts, mut changed) = self.eval_expr(fidx, table);
        self.taint_sites(ts);
        self.record_index_field(key, ty, sites);
        if ts.is_mixed() || (!ts.has_any_site() && tt != ValType::Unknown) {
            self.unknown_field_write_keys[key.0 as usize] = true;
        }
        for site in ts.iter_sites() {
            self.record_site_field_write(site, key, ty, sites, false);
            changed |= self.record_site_field_fn(site, key, ty, fns)
                | self.record_site_index_target(site, key, ty, sites);
        }
        let ki = key.0 as usize;
        changed
            | join_val(&mut self.field_types[ki], ty)
            | join_site(&mut self.field_sites[ki], sites, ty)
            | join_fn(&mut self.field_fns[ki], fns, ty)
    }

    fn assign_index(&mut self, fidx: usize, table: &IrExpr, key: &IrExpr, ty: ValType, val_sites: SiteMask) -> bool {
        let (tt, ts, c0) = self.eval_expr(fidx, table);
        let (kt, _, c1) = self.eval_expr(fidx, key);
        if !matches!(kt, ValType::Int | ValType::IntOrNil | ValType::Float | ValType::Unknown) {
            self.taint_sites(val_sites);
            self.mark_bad_escape(val_sites);
            self.taint_sites(ts);
            if ts.is_mixed() || (!ts.has_any_site() && tt != ValType::Unknown) {
                self.unknown_dyn_str_write = true;
            } else {
                self.dyn_str_write_sites = self.dyn_str_write_sites.union(ts);
            }
            return c0 | c1;
        }
        let mut changed = c0 | c1;
        if ts.is_mixed() || (!ts.has_any_site() && tt != ValType::Unknown) {
            self.taint_sites(val_sites);
            self.mark_bad_escape(val_sites);
        }
        for site in ts.iter_sites() {
            self.site_has_int_index[site] = true;
            changed |= join_val(&mut self.site_elem_types[site], ty);
            changed |= join_site(&mut self.site_elem_sites[site], val_sites, ty);
        }
        changed
    }

    fn assign_upval_target(&mut self, fidx: usize, uid: UpvalId, ty: ValType, sites: SiteMask, fns: FnMask) -> bool {
        let Some((rf, rl)) = self.resolve_root_local(fidx, uid) else {
            return false;
        };
        join_val(&mut self.local_types[rf][rl], ty)
            | join_site(&mut self.local_sites[rf][rl], sites, ty)
            | join_fn(&mut self.local_fns[rf][rl], fns, ty)
    }

    fn resolve_root_local(&self, mut fidx: usize, mut uid: UpvalId) -> Option<(usize, usize)> {
        loop {
            let cap = self.prog.funcs[fidx].upvals.get(uid.0 as usize)?;
            let parent = self.prog.funcs[fidx].parent?;
            if !cap.from_parent_upval {
                return Some((parent, cap.source_index as usize));
            }
            fidx = parent;
            uid = UpvalId(cap.source_index);
        }
    }

    fn visit_return(&mut self, fidx: usize, vals: &[IrExpr]) -> bool {
        let (ty, sites, mut changed) =
            vals.first().map_or((ValType::Nil, SiteMask::NIL, false), |e| self.eval_expr(fidx, e));
        let fns = vals.first().map_or(FnMask::EMPTY, |e| self.peek_expr_fns(fidx, e));
        vals.iter().skip(1).for_each(|e| changed |= self.eval_expr(fidx, e).2);
        changed
            | join_val(&mut self.func_returns[fidx], ty)
            | join_site(&mut self.return_sites[fidx], sites, ty)
            | join_fn(&mut self.return_fns[fidx], fns, ty)
    }

    fn visit_call(&mut self, fidx: usize, call: &IrCall) -> (ValType, SiteMask, bool) {
        let (ct, cs, mut changed) = self.eval_expr(fidx, &call.callee);
        let arg_results: Vec<_> = call.args.iter().map(|a| self.eval_expr(fidx, a)).collect();
        arg_results.iter().for_each(|(_, _, c)| changed |= *c);
        self.record_call_recv_sites(fidx, call, cs);
        match self.try_resolve_site_call(fidx, call, ct, cs) {
            crate::types_methods::SiteCallOutcome::Propagated(fids, recv) => {
                return self.propagate_fn_list(fidx, &fids, recv, &call.args, &arg_results, changed);
            }
            crate::types_methods::SiteCallOutcome::Pending => {
                self.saw_pending_call = true;
                return (ValType::Unknown, SiteMask::EMPTY, changed);
            }
            crate::types_methods::SiteCallOutcome::Fallback => {}
        }
        if let Some(targets) = self.resolve_call_targets(ct, &call.callee, call.method) {
            let fids = match targets {
                CallTargets::One(fid) => vec![fid],
                CallTargets::MethodKey(ki) => self.method_candidates[ki].clone(),
            };
            let recv = call.method.is_some().then_some((ct, cs));
            return self.propagate_fn_list(fidx, &fids, recv, &call.args, &arg_results, changed);
        }
        self.visit_call_fallback(fidx, call, ct, &arg_results, changed)
    }

    fn visit_call_fallback(
        &mut self,
        fidx: usize,
        call: &IrCall,
        ct: ValType,
        arg_results: &[(ValType, SiteMask, bool)],
        mut changed: bool,
    ) -> (ValType, SiteMask, bool) {
        if let ValType::Builtin(bf) = ct {
            return self.visit_builtin_call(fidx, bf, &call.args, arg_results, changed);
        }
        let cfns = self.peek_expr_fns(fidx, &call.callee);
        if call.method.is_none() && matches!(ct, ValType::Fn(_) | ValType::Unknown) && !cfns.is_mixed() {
            if cfns.has_any_fn() {
                let fids: Vec<FuncId> = cfns.iter_fns().map(|i| FuncId(i as u32)).collect();
                return self.propagate_fn_list(fidx, &fids, None, &call.args, arg_results, changed);
            }
            if ct == ValType::Unknown && !self.allow_pending_fallback {
                self.saw_pending_call = true;
                return (ValType::Unknown, SiteMask::EMPTY, changed);
            }
        }
        changed |= self.record_fallback_call(call, ct);
        for (_, asites, _) in arg_results {
            self.taint_sites(*asites);
            self.mark_bad_escape(*asites);
        }
        (ValType::Any, SiteMask::EMPTY, changed)
    }

    fn mark_bad_escape(&mut self, sites: SiteMask) {
        for s in sites.iter_sites() {
            if s < self.site_bad_escape.len() {
                self.site_bad_escape[s] = true;
            }
        }
    }

    fn mark_struct_bad_escape(&mut self, sites: SiteMask) {
        for s in sites.iter_sites() {
            if s < self.site_struct_bad_escape.len() {
                self.site_struct_bad_escape[s] = true;
            }
        }
    }

    fn propagate_fn_list(
        &mut self,
        fidx: usize,
        fids: &[FuncId],
        recv: Option<(ValType, SiteMask)>,
        call_args: &[IrExpr],
        arg_results: &[(ValType, SiteMask, bool)],
        mut changed: bool,
    ) -> (ValType, SiteMask, bool) {
        let offset = usize::from(recv.is_some());
        let arg_fns: Vec<FnMask> = call_args.iter().map(|a| self.peek_expr_fns(fidx, a)).collect();
        let mut ret_ty = ValType::Unknown;
        let mut ret_sites = SiteMask::EMPTY;
        for &fid in fids {
            changed |= self.mark_func_live(fid);
            if let Some((rt, rs)) = recv {
                changed |= self.propagate_param(fid, 0, rt, rs, FnMask::EMPTY);
            }
            for (idx, (at, asites, _)) in arg_results.iter().enumerate() {
                changed |= self.propagate_param(fid, idx + offset, *at, *asites, arg_fns[idx]);
            }
            let pcount = self.prog.funcs[fid.0 as usize].params.len();
            for pidx in (offset + arg_results.len())..pcount {
                changed |= self.propagate_param(fid, pidx, ValType::Nil, SiteMask::NIL, FnMask::EMPTY);
            }
            ret_ty = ret_ty.join(self.func_returns[fid.0 as usize]);
            ret_sites = ret_sites.union(self.return_sites[fid.0 as usize]);
        }
        (ret_ty, ret_sites, changed)
    }

    fn visit_builtin_call(
        &mut self,
        fidx: usize,
        bf: BuiltinFn,
        args: &[IrExpr],
        arg_results: &[(ValType, SiteMask, bool)],
        mut changed: bool,
    ) -> (ValType, SiteMask, bool) {
        match bf {
            BuiltinFn::Pcall => {
                changed |= self.record_pcall_live(fidx, args, arg_results.first().map(|r| r.0));
            }
            BuiltinFn::Tonumber
                if self.arg_int_only
                    && !self.arg_table_mutated
                    && args.len() == 1
                    && crate::types_scan::is_arg_index_expr(&args[0]) =>
            {
                return (ValType::IntOrNil, SiteMask::NIL, changed);
            }
            BuiltinFn::Setmetatable => {
                if let Some(&(t0, s0, _)) = arg_results.first() {
                    self.record_meta_sites(t0, s0);
                    self.meta_arg0_sites = self.meta_arg0_sites.union(s0);
                }
                if let Some(&(t1, s1, _)) = arg_results.get(1) {
                    self.record_meta_sites(t1, s1);
                    self.meta_target_sites = self.meta_target_sites.union(s1);
                }
                if let (Some(&(_, s0, _)), Some(&(t1, s1, _))) = (arg_results.first(), arg_results.get(1)) {
                    changed |= self.record_site_metatable(s0, t1, s1);
                }
                let ret_ty = arg_results.first().map_or(ValType::Table, |(t, _, _)| {
                    if matches!(*t, ValType::Struct(..)) { *t } else { ValType::Table }
                });
                return (
                    ret_ty,
                    arg_results.first().map_or(SiteMask::EMPTY, |(_, s, _)| *s),
                    changed,
                );
            }
            BuiltinFn::Rawget => {
                if let (Some(&(tt, ts, _)), Some(&(kt, _, _))) = (arg_results.first(), arg_results.get(1))
                    && !matches!(kt, ValType::Int | ValType::IntOrNil | ValType::Float | ValType::Unknown)
                {
                    if ts.is_mixed() || (!ts.has_any_site() && tt != ValType::Unknown) {
                        self.unknown_dyn_str_read = true;
                    } else {
                        self.dyn_str_read_sites = self.dyn_str_read_sites.union(ts);
                    }
                }
            }
            BuiltinFn::Rawset => {
                if let Some(&(kt, _, _)) = arg_results.get(1)
                    && !matches!(kt, ValType::Int | ValType::IntOrNil | ValType::Float | ValType::Unknown)
                {
                    self.unknown_dyn_str_write = true;
                }
            }
            BuiltinFn::Rawlen => {
                if let Some(&(t0, s0, _)) = arg_results.first() {
                    self.record_len_sites(t0, s0);
                }
            }
            _ => {}
        }
        if matches!(
            bf,
            BuiltinFn::Pairs
                | BuiltinFn::Ipairs
                | BuiltinFn::Next
                | BuiltinFn::Rawget
                | BuiltinFn::Rawset
                | BuiltinFn::TblInsert
                | BuiltinFn::TblRemove
                | BuiltinFn::TblConcat
        ) {
            self.uses_table_only_builtin = true;
            arg_results.iter().for_each(|(_, asites, _)| {
                self.mark_bad_escape(*asites);
                self.mark_struct_bad_escape(*asites);
            });
        }
        if !matches!(
            bf,
            BuiltinFn::Rawlen | BuiltinFn::Type | BuiltinFn::Ipairs | BuiltinFn::Rawequal | BuiltinFn::Setmetatable
        ) {
            arg_results.iter().for_each(|(_, asites, _)| self.taint_sites(*asites));
        }
        let ret_ty = match bf {
            BuiltinFn::MathAbs => match arg_results.first().map(|r| r.0) {
                Some(ValType::Unknown) => ValType::Unknown,
                Some(ValType::Int | ValType::IntOrNil) => ValType::Int,
                Some(ValType::Float) => ValType::Float,
                _ => ValType::Any,
            },
            BuiltinFn::MathMin | BuiltinFn::MathMax if !arg_results.is_empty() => {
                if arg_results.iter().any(|r| r.0 == ValType::Unknown) {
                    ValType::Unknown
                } else if arg_results.iter().all(|r| matches!(r.0, ValType::Int | ValType::IntOrNil)) {
                    ValType::Int
                } else if arg_results.iter().all(|r| matches!(r.0, ValType::Int | ValType::IntOrNil | ValType::Float)) {
                    ValType::Float
                } else {
                    ValType::Any
                }
            }
            BuiltinFn::MathFloor | BuiltinFn::MathCeil => match arg_results.first().map(|r| r.0) {
                Some(ValType::Unknown) => ValType::Unknown,
                Some(ValType::Int | ValType::IntOrNil) => ValType::Int,
                _ => ValType::Any,
            },
            _ => builtin_return_type(bf),
        };
        (ret_ty, SiteMask::EMPTY, changed)
    }

    pub(crate) fn expr_type_sites_nonrec(&self, fidx: usize, expr: &IrExpr) -> (ValType, SiteMask) {
        match expr {
            IrExpr::Local(l) => (self.local_types[fidx][l.0 as usize], self.local_sites[fidx][l.0 as usize]),
            IrExpr::Global(g) => (self.global_types[g.0 as usize], self.global_sites[g.0 as usize]),
            IrExpr::Upval(u, _) => self.resolve_root_local(fidx, *u)
                .map_or((ValType::Any, SiteMask::EMPTY), |(rf, rl)| (self.local_types[rf][rl], self.local_sites[rf][rl])),
            IrExpr::Closure(fid) => (ValType::Fn(Some(*fid)), SiteMask::EMPTY),
            IrExpr::Field { key, .. } => (self.field_types[key.0 as usize], self.field_sites[key.0 as usize]),
            IrExpr::Table { site, .. } => (self.site_arr_kind_ty(*site), SiteMask::single(*site)),
            _ => (ValType::Any, SiteMask::EMPTY),
        }
    }

    pub(crate) fn static_call_targets(&self, fidx: usize, call: &IrCall) -> Option<Vec<FuncId>> {
        let (ct, cs) = self.expr_type_sites_nonrec(fidx, &call.callee);
        if let Some(fids) = self.static_site_call_targets(fidx, call, ct, cs) {
            return Some(fids);
        }
        if let Some(targets) = self.resolve_call_targets(ct, &call.callee, call.method) {
            return Some(match targets {
                CallTargets::One(fid) => vec![fid],
                CallTargets::MethodKey(ki) => self.method_candidates[ki].clone(),
            });
        }
        if call.method.is_none() && matches!(ct, ValType::Fn(_) | ValType::Unknown) {
            let cfns = self.peek_expr_fns(fidx, &call.callee);
            if !cfns.is_mixed() && cfns.has_any_fn() {
                return Some(cfns.iter_fns().map(|i| FuncId(i as u32)).collect());
            }
        }
        None
    }

    fn resolve_call_targets(&self, callee_ty: ValType, callee: &IrExpr, method: Option<StrId>) -> Option<CallTargets> {
        if method.is_none() && let ValType::Fn(Some(fid)) = callee_ty {
            return Some(CallTargets::One(fid));
        }
        if let Some(m) = method {
            return self.method_targets_for(m);
        }
        if let IrExpr::Field { key, .. } = callee {
            return self.method_targets_for(*key);
        }
        None
    }

    fn method_targets_for(&self, key: StrId) -> Option<CallTargets> {
        if !self.methods_sound_active {
            return None;
        }
        let ki = key.0 as usize;
        match self.method_targets[ki] {
            MethodState::One(fid) => Some(CallTargets::One(fid)),
            MethodState::MultiClosure if !self.method_candidates[ki].is_empty() => {
                Some(CallTargets::MethodKey(ki))
            }
            _ => None,
        }
    }

    fn propagate_param(&mut self, fid: FuncId, pidx: usize, ty: ValType, sites: SiteMask, fns: FnMask) -> bool {
        let Some(lid) = self.prog.funcs[fid.0 as usize].params.get(pidx) else {
            return false;
        };
        let fi = fid.0 as usize;
        let li = lid.0 as usize;
        join_val(&mut self.local_types[fi][li], ty)
            | join_site(&mut self.local_sites[fi][li], sites, ty)
            | join_fn(&mut self.local_fns[fi][li], fns, ty)
    }

    fn eval_expr(&mut self, fidx: usize, expr: &IrExpr) -> (ValType, SiteMask, bool) {
        match expr {
            IrExpr::Nil => (ValType::Nil, SiteMask::NIL, false),
            IrExpr::Bool(_) => (ValType::Bool, SiteMask::EMPTY, false),
            IrExpr::Int(_) => (ValType::Int, SiteMask::EMPTY, false),
            IrExpr::Float(_) => (ValType::Float, SiteMask::EMPTY, false),
            IrExpr::Str(_) => (ValType::Str, SiteMask::EMPTY, false),
            IrExpr::Local(l) => (self.local_types[fidx][l.0 as usize], self.local_sites[fidx][l.0 as usize], false),
            IrExpr::Global(g) => (self.global_types[g.0 as usize], self.global_sites[g.0 as usize], false),
            IrExpr::Closure(fid) => {
                if let Some(slot) = self.closure_seen_live.get_mut(fid.0 as usize) {
                    *slot = true;
                }
                (ValType::Fn(Some(*fid)), SiteMask::EMPTY, false)
            }
            _ => self.eval_expr_compound(fidx, expr),
        }
    }

    fn eval_expr_compound(&mut self, fidx: usize, expr: &IrExpr) -> (ValType, SiteMask, bool) {
        match expr {
            IrExpr::BuiltinFn(bf) => (ValType::Builtin(*bf), SiteMask::EMPTY, false),
            IrExpr::Upval(u, _) => self.resolve_root_local(fidx, *u)
                .map_or((ValType::Any, SiteMask::EMPTY, false), |(rf, rl)| (self.local_types[rf][rl], self.local_sites[rf][rl], false)),
            IrExpr::Table { site, fields } => self.eval_table_expr(fidx, *site, fields),
            IrExpr::Unary { op, expr: inner } => {
                let (t, ts, c) = self.eval_expr(fidx, inner);
                if *op == UnOp::Len {
                    self.record_len_sites(t, ts);
                }
                (unary_result_type(*op, t), SiteMask::EMPTY, c)
            }
            IrExpr::Binary { op, left, right } => self.eval_binary(fidx, *op, left, right),
            IrExpr::Call(call) => self.visit_call(fidx, call),
            IrExpr::Field { table, key } => {
                let (tt, ts, c) = self.eval_expr(fidx, table);
                self.taint_sites(ts);
                let (ty, fsites) = self.resolve_field_type_sites(tt, *key);
                (ty, fsites, c)
            }
            IrExpr::Index { table, key } => self.eval_index(fidx, table, key),
            IrExpr::ArgTable | IrExpr::BuiltinLib(_) => (ValType::Table, SiteMask::EMPTY, false),
            _ => (ValType::Any, SiteMask::EMPTY, false),
        }
    }

    fn eval_binary(&mut self, fidx: usize, op: BinOp, left: &IrExpr, right: &IrExpr) -> (ValType, SiteMask, bool) {
        if op == BinOp::Or && matches!(right, IrExpr::Nil) {
            if let IrExpr::Binary { op: BinOp::And, left: a, right: b } = left {
                let (_, _, c1) = self.eval_expr(fidx, a);
                let allow_g = crate::types_live::expr_is_pure_no_call(b);
                let saved = self.push_non_nil_narrow(fidx, a, allow_g);
                let (bt, bs, c2) = self.eval_expr(fidx, b);
                self.pop_non_nil_narrow(fidx, saved);
                return (bt.join(ValType::Nil), bs.with_nil(), c1 | c2);
            }
        }
        let (lt, ls, c1) = self.eval_expr(fidx, left);
        let (rt, rs, c2) = if op == BinOp::And {
            let allow_g = crate::types_live::expr_is_pure_no_call(right);
            let saved = self.push_non_nil_narrow(fidx, left, allow_g);
            let res = self.eval_expr(fidx, right);
            self.pop_non_nil_narrow(fidx, saved);
            res
        } else {
            self.eval_expr(fidx, right)
        };
        let sites = match op {
            BinOp::Or if lt == ValType::IntOrNil && rt == ValType::Int => SiteMask::EMPTY,
            BinOp::Or => ls.union(rs),
            BinOp::And => rs,
            _ => SiteMask::EMPTY,
        };
        (binary_result_type(op, lt, rt), sites, c1 | c2)
    }

    fn eval_table_expr(&mut self, fidx: usize, site: TableSiteId, fields: &[IrTableField]) -> (ValType, SiteMask, bool) {
        let mut changed = false;
        let si = site.0 as usize;
        for f in fields {
            match f {
                IrTableField::Positional(e) => {
                    let (t, es, c) = self.eval_expr(fidx, e);
                    self.site_has_int_index[si] = true;
                    changed |= c
                        | join_val(&mut self.site_elem_types[si], t)
                        | join_site(&mut self.site_elem_sites[si], es, t);
                }
                IrTableField::Named(k, e) => {
                    let (t, es, c) = self.eval_expr(fidx, e);
                    let fns = self.peek_expr_fns(fidx, e);
                    self.record_index_field(*k, t, es);
                    self.record_site_field_write(si, *k, t, es, true);
                    changed |= c
                        | join_val(&mut self.field_types[k.0 as usize], t)
                        | join_site(&mut self.field_sites[k.0 as usize], es, t)
                        | join_fn(&mut self.field_fns[k.0 as usize], fns, t)
                        | self.record_site_field_fn(si, *k, t, fns)
                        | self.record_site_index_target(si, *k, t, es);
                }
                IrTableField::Indexed(k, v) => {
                    let (_, _, c1) = self.eval_expr(fidx, k);
                    let (_, _, c2) = self.eval_expr(fidx, v);
                    self.site_bad_escape[si] = true;
                    self.site_struct_bad_escape[si] = true;
                    changed |= c1 | c2;
                }
            }
        }
        (self.site_arr_kind_ty(site), SiteMask::single(site), changed)
    }

    fn eval_index(&mut self, fidx: usize, table: &IrExpr, key: &IrExpr) -> (ValType, SiteMask, bool) {
        let (tt, ts, c1) = self.eval_expr(fidx, table);
        let (kt, _, c2) = self.eval_expr(fidx, key);
        let is_int_key = matches!(kt, ValType::Int | ValType::IntOrNil | ValType::Float | ValType::Unknown);
        if !is_int_key {
            self.taint_sites(ts);
            if ts.is_mixed() || (!ts.has_any_site() && tt != ValType::Unknown) {
                self.unknown_dyn_str_read = true;
            } else {
                self.dyn_str_read_sites = self.dyn_str_read_sites.union(ts);
            }
        }
        let out_ty = if is_int_key {
            index_result_type(tt, ts, &self.site_elem_types, &self.arr_elem_types)
        } else {
            ValType::Any
        };
        let out_sites = if is_int_key {
            index_result_sites(tt, ts, &self.site_elem_sites)
        } else {
            SiteMask::EMPTY
        };
        (out_ty, out_sites, c1 | c2)
    }

    fn record_call_recv_sites(&mut self, fidx: usize, call: &IrCall, callee_sites: SiteMask) {
        if call.method.is_some() {
            self.method_recv_sites = self.method_recv_sites.union(callee_sites);
        } else if let IrExpr::Field { table, .. } = &*call.callee {
            let (_, ts, _) = self.eval_expr(fidx, table);
            self.method_recv_sites = self.method_recv_sites.union(ts);
        }
    }

    fn record_meta_sites(&mut self, ty: ValType, sites: SiteMask) {
        if sites.is_mixed() || (!sites.has_any_site() && !matches!(ty, ValType::Nil | ValType::Unknown)) {
            self.unknown_meta_site = true;
        }
        self.meta_related_sites = self.meta_related_sites.union(sites);
    }

    fn record_index_field(&mut self, key: StrId, ty: ValType, sites: SiteMask) {
        if Some(key) == self.index_str_id {
            self.record_meta_sites(ty, sites);
            self.meta_target_sites = self.meta_target_sites.union(sites);
            if !matches!(ty, ValType::Table | ValType::Struct(..) | ValType::Nil | ValType::Unknown) {
                self.has_fn_index_metamethod = true;
            }
        }
    }

    fn record_len_sites(&mut self, ty: ValType, sites: SiteMask) {
        if sites.is_mixed() || (!sites.has_any_site() && !matches!(ty, ValType::Unknown | ValType::Str)) {
            self.unknown_len_site = true;
            return;
        }
        for site in sites.iter_sites() {
            self.site_uses_len[site] = true;
        }
    }

    fn site_arr_kind_ty(&self, site: TableSiteId) -> ValType {
        let i = site.0 as usize;
        if let Some(sid) = self.site_struct_shape[i] {
            return ValType::Struct(sid, false);
        }
        if let Some(sk) = self.site_sized_key[i] {
            return ValType::SizedArr(sk, false, self.site_arr_elem_id[i]);
        }
        if self.site_eligible[i] == 0 || !self.site_has_int_index[i] {
            return ValType::Table;
        }
        let track_len = self.unknown_len_site || self.site_uses_len[i];
        arr_kind_for_elem(self.site_elem_types[i])
            .map_or(ValType::Table, |k| ValType::Arr(k, false, track_len, self.site_arr_elem_id[i]))
    }

    fn taint_sites(&mut self, mask: SiteMask) {
        for site in mask.iter_sites() {
            self.site_eligible[site] = 0;
        }
    }

    pub(crate) fn resolve_field_type_sites(&self, tt: ValType, key: StrId) -> (ValType, SiteMask) {
        if let ValType::Struct(sid, _) = tt
            && let Some(fi) = self.find_struct_field(sid, key)
        {
            let mut sites = if fi.always_init { SiteMask::EMPTY } else { SiteMask::NIL };
            for (si, sopt) in self.site_struct_shape.iter().enumerate() {
                if *sopt == Some(sid)
                    && let Some(w) = self.site_field_writes[si].iter().find(|w| w.key == key)
                {
                    sites = sites.union(w.sites);
                }
            }
            let ki = key.0 as usize;
            if !fi.always_init && self.meta_defined_keys[ki] {
                return (fi.val_ty.join(self.field_types[ki]), sites.union(self.field_sites[ki]));
            }
            return (fi.val_ty, sites);
        }
        (self.field_types[key.0 as usize], self.field_sites[key.0 as usize])
    }

    pub(crate) fn peek_expr_type_sites(&self, fidx: usize, expr: &IrExpr) -> (ValType, SiteMask) {
        match expr {
            IrExpr::Nil => (ValType::Nil, SiteMask::NIL),
            IrExpr::Bool(_) => (ValType::Bool, SiteMask::EMPTY),
            IrExpr::Int(_) => (ValType::Int, SiteMask::EMPTY),
            IrExpr::Float(_) => (ValType::Float, SiteMask::EMPTY),
            IrExpr::Str(_) => (ValType::Str, SiteMask::EMPTY),
            IrExpr::ArgTable | IrExpr::BuiltinLib(_) => (ValType::Table, SiteMask::EMPTY),
            IrExpr::BuiltinFn(bf) => (ValType::Builtin(*bf), SiteMask::EMPTY),
            IrExpr::Closure(fid) => (ValType::Fn(Some(*fid)), SiteMask::EMPTY),
            IrExpr::Local(l) => (self.local_types[fidx][l.0 as usize], self.local_sites[fidx][l.0 as usize]),
            IrExpr::Global(g) => (self.global_types[g.0 as usize], self.global_sites[g.0 as usize]),
            IrExpr::Upval(u, _) => self.resolve_root_local(fidx, *u)
                .map_or((ValType::Any, SiteMask::EMPTY), |(rf, rl)| (self.local_types[rf][rl], self.local_sites[rf][rl])),
            IrExpr::Field { table, key } => {
                let (tt, _) = self.peek_expr_type_sites(fidx, table);
                self.resolve_field_type_sites(tt, *key)
            }
            IrExpr::Table { site, .. } => (self.site_arr_kind_ty(*site), SiteMask::single(*site)),
            IrExpr::Index { table, key } => self.peek_index_type_sites(fidx, table, key),
            IrExpr::Binary { op, left, right } => self.peek_binary_type_sites(fidx, *op, left, right),
            IrExpr::Call(c) => self.peek_call_type_sites(fidx, c),
            IrExpr::Unary { op, expr: inner } => {
                let (t, _) = self.peek_expr_type_sites(fidx, inner);
                (unary_result_type(*op, t), SiteMask::EMPTY)
            }
        }
    }

    fn peek_index_type_sites(&self, fidx: usize, table: &IrExpr, key: &IrExpr) -> (ValType, SiteMask) {
        let (tt, ts) = self.peek_expr_type_sites(fidx, table);
        let (kt, _) = self.peek_expr_type_sites(fidx, key);
        if matches!(kt, ValType::Int | ValType::Float | ValType::Unknown) {
            (
                index_result_type(tt, ts, &self.site_elem_types, &self.arr_elem_types),
                index_result_sites(tt, ts, &self.site_elem_sites),
            )
        } else {
            (ValType::Any, SiteMask::EMPTY)
        }
    }

    fn peek_binary_type_sites(&self, fidx: usize, op: BinOp, left: &IrExpr, right: &IrExpr) -> (ValType, SiteMask) {
        if op == BinOp::Or && matches!(right, IrExpr::Nil) {
            if let IrExpr::Binary { op: BinOp::And, right: b, .. } = left {
                let (bt, bs) = self.peek_expr_type_sites(fidx, b);
                return (bt.join(ValType::Nil), bs.with_nil());
            }
        }
        let (lt, ls) = self.peek_expr_type_sites(fidx, left);
        let (rt, rs) = self.peek_expr_type_sites(fidx, right);
        let sites = match op {
            BinOp::Or if lt == ValType::IntOrNil && rt == ValType::Int => SiteMask::EMPTY,
            BinOp::Or => ls.union(rs),
            BinOp::And => rs,
            _ => SiteMask::EMPTY,
        };
        (binary_result_type(op, lt, rt), sites)
    }

    fn peek_call_type_sites(&self, fidx: usize, call: &IrCall) -> (ValType, SiteMask) {
        let (ct, cs) = self.peek_expr_type_sites(fidx, &call.callee);
        if let Some(res) = self.peek_site_call_type_sites(fidx, call, ct, cs) {
            return res;
        }
        let Some(targets) = self.resolve_call_targets(ct, &call.callee, call.method) else {
            if let ValType::Builtin(bf) = ct {
                if bf == BuiltinFn::Setmetatable && !call.args.is_empty() {
                    return self.peek_expr_type_sites(fidx, &call.args[0]);
                }
                return (builtin_return_type(bf), SiteMask::EMPTY);
            }
            if call.method.is_none()
                && let Some(res) = self.peek_indirect_call_type_sites(fidx, &call.callee, ct)
            {
                return res;
            }
            return (ValType::Any, SiteMask::EMPTY);
        };
        let mut ret_ty = ValType::Unknown;
        let mut ret_sites = SiteMask::EMPTY;
        match targets {
            CallTargets::One(fid) => {
                ret_ty = self.func_returns[fid.0 as usize];
                ret_sites = self.return_sites[fid.0 as usize];
            }
            CallTargets::MethodKey(ki) => {
                for &fid in &self.method_candidates[ki] {
                    ret_ty = ret_ty.join(self.func_returns[fid.0 as usize]);
                    ret_sites = ret_sites.union(self.return_sites[fid.0 as usize]);
                }
            }
        }
        (ret_ty, ret_sites)
    }

    fn peek_indirect_call_type_sites(&self, fidx: usize, callee: &IrExpr, ct: ValType) -> Option<(ValType, SiteMask)> {
        if !matches!(ct, ValType::Fn(_) | ValType::Unknown) {
            return None;
        }
        let cfns = self.peek_expr_fns(fidx, callee);
        if cfns.is_mixed() {
            return None;
        }
        if cfns.has_any_fn() {
            let mut ret_ty = ValType::Unknown;
            let mut ret_sites = SiteMask::EMPTY;
            for fi in cfns.iter_fns() {
                ret_ty = ret_ty.join(self.func_returns[fi]);
                ret_sites = ret_sites.union(self.return_sites[fi]);
            }
            return Some((ret_ty, ret_sites));
        }
        (ct == ValType::Unknown).then_some((ValType::Unknown, SiteMask::EMPTY))
    }

    pub(crate) fn peek_expr_fns(&self, fidx: usize, expr: &IrExpr) -> FnMask {
        match expr {
            IrExpr::Closure(fid) => FnMask::single(*fid),
            IrExpr::Local(l) => self.local_fns[fidx][l.0 as usize],
            IrExpr::Global(g) => self.global_fns[g.0 as usize],
            IrExpr::Upval(u, _) => self
                .resolve_root_local(fidx, *u)
                .map_or(FnMask::MIXED, |(rf, rl)| self.local_fns[rf][rl]),
            IrExpr::Field { key, .. } => self.field_fns[key.0 as usize],
            IrExpr::Binary { op: BinOp::Or, left, right } => {
                self.peek_expr_fns(fidx, left).union(self.peek_expr_fns(fidx, right))
            }
            IrExpr::Binary { op: BinOp::And, right, .. } => self.peek_expr_fns(fidx, right),
            IrExpr::Call(c) => self.static_call_targets(fidx, c).map_or(FnMask::MIXED, |fids| {
                fids.into_iter()
                    .fold(FnMask::EMPTY, |acc, fid| acc.union(self.return_fns[fid.0 as usize]))
            }),
            IrExpr::Nil
            | IrExpr::Bool(_)
            | IrExpr::Int(_)
            | IrExpr::Float(_)
            | IrExpr::Str(_)
            | IrExpr::BuiltinFn(_)
            | IrExpr::BuiltinLib(_)
            | IrExpr::ArgTable
            | IrExpr::Table { .. } => FnMask::EMPTY,
            _ => FnMask::MIXED,
        }
    }
}

fn with_maybe_nil_arr(ty: ValType) -> ValType {
    match ty {
        ValType::Arr(k, _, track_len, eid) => ValType::Arr(k, true, track_len, eid),
        ValType::SizedArr(k, _, eid) => ValType::SizedArr(k, true, eid),
        other => other,
    }
}

fn update_arr_slot(
    slot: &mut ValType,
    mask: SiteMask,
    force_maybe_nil: bool,
    kinds: &[Option<u16>],
    len_flags: &[bool],
    site_elem_ids: &[u16],
    site_sized: &[Option<StrId>],
) {
    if let Some(ty) = packed_type_for_sites(mask, kinds, len_flags, site_elem_ids, site_sized) {
        *slot = if force_maybe_nil { with_maybe_nil_arr(ty) } else { ty };
    } else if matches!(*slot, ValType::SizedArr(..)) {
        *slot = ValType::Table;
    }
}

fn force_arr_track_len(ty: &mut ValType) {
    if let ValType::Arr(k, maybe_nil, _, eid) = *ty {
        *ty = ValType::Arr(k, maybe_nil, true, eid);
    }
}

fn block_always_returns(block: &IrBlock) -> bool {
    block.stmts.iter().any(stmt_always_returns)
}

fn stmt_always_returns(stmt: &IrStmt) -> bool {
    match stmt {
        IrStmt::Return(_) => true,
        IrStmt::Do(inner) => block_always_returns(inner),
        IrStmt::If { branches, else_block: Some(eb) } => {
            branches.iter().all(|(_, b)| block_always_returns(b)) && block_always_returns(eb)
        }
        _ => false,
    }
}
