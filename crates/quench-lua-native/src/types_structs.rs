//! Connected-component static struct shape inference (`KIND_STRUCT`) and type promotion.

use crate::abi::{
    FIELD_BOOL, FIELD_F64, FIELD_I64, FIELD_I64_OPT, FIELD_VAL, MAX_STRUCT_FIELDS, PTR_ALIGN,
    STRUCT_FIELDS_OFF,
};
use crate::hir::*;
use crate::types::Analyzer;
use crate::types_arrays::expr_mentions_local;
use crate::types_lattice::*;

struct UnionFind {
    parent: Vec<usize>,
}

impl UnionFind {
    fn new(n: usize) -> Self {
        Self { parent: (0..n).collect() }
    }

    fn find(&mut self, mut x: usize) -> usize {
        while self.parent[x] != x {
            self.parent[x] = self.parent[self.parent[x]];
            x = self.parent[x];
        }
        x
    }

    fn union(&mut self, a: usize, b: usize) {
        let ra = self.find(a);
        let rb = self.find(b);
        if ra != rb {
            let (lo, hi) = if ra < rb { (ra, rb) } else { (rb, ra) };
            self.parent[hi] = lo;
        }
    }
}

impl<'a> Analyzer<'a> {
    pub(crate) fn find_struct_field(&self, shape_id: u16, key: StrId) -> Option<&StructFieldInfo> {
        self.struct_shapes.get(shape_id as usize)?.fields.iter().find(|f| f.key == key)
    }

    pub(crate) fn detect_and_promote_structs(&mut self) {
        let ns = self.prog.num_table_sites;
        let nstr = self.prog.strings.len();
        self.site_struct_shape = vec![None; ns];
        self.struct_shapes.clear();
        self.meta_defined_keys = self.compute_meta_defined_keys(nstr);
        if self.unknown_meta_site || self.unknown_dyn_str_write {
            return;
        }
        let eligible = self.compute_struct_eligible(ns);
        let seq_inits = self.collect_struct_seq_inits(ns);
        let mut uf = self.build_struct_union_find(ns, &eligible);
        let comps = group_components(ns, &eligible, &mut uf);
        let key_freq = self.compute_component_key_freq(&comps, nstr);
        for comp in comps {
            if let Some(info) = self.build_shape_info(comp.as_slice(), &seq_inits, &key_freq) {
                let sid = info.shape_id;
                for &si in &comp {
                    self.site_struct_shape[si] = Some(sid);
                }
                self.struct_shapes.push(info);
            }
        }
        self.promote_struct_types();
    }

    fn compute_meta_defined_keys(&self, nstr: usize) -> Vec<bool> {
        if self.has_fn_index_metamethod || self.unknown_meta_site {
            return vec![true; nstr];
        }
        let mut keys = vec![false; nstr];
        for si in self.meta_target_sites.iter_sites() {
            if let Some(writes) = self.site_field_writes.get(si) {
                for w in writes {
                    keys[w.key.0 as usize] = true;
                }
            }
        }
        keys
    }

    fn compute_struct_eligible(&self, ns: usize) -> Vec<bool> {
        let arr_kinds = self.compute_site_arr_kinds();
        let any_unknown_field_write = self.unknown_field_write_keys.iter().any(|&b| b);
        let mut out = vec![false; ns];
        for si in 0..ns.min(MAX_TRACKED_SITES) {
            let bad_struct = self.site_struct_bad_escape[si]
                || (self.site_bad_escape[si] && (self.uses_table_only_builtin || any_unknown_field_write));
            if arr_kinds[si].is_some()
                || self.site_sized_key[si].is_some()
                || self.site_has_int_index[si]
                || self.site_uses_len[si]
                || bad_struct
                || self.meta_target_sites.contains_site(si)
                || self.dyn_str_read_sites.contains_site(si)
                || self.dyn_str_write_sites.contains_site(si)
            {
                continue;
            }
            let nf = self.site_field_writes[si].len();
            let zero_meta = nf == 0 && self.meta_arg0_sites.contains_site(si);
            if (1..=MAX_STRUCT_FIELDS).contains(&nf) || zero_meta {
                out[si] = true;
            }
        }
        out
    }

    fn build_struct_union_find(&self, ns: usize, eligible: &[bool]) -> UnionFind {
        let mut uf = UnionFind::new(ns);
        let mut union_mask = |mask: SiteMask| {
            if mask.is_mixed() || !mask.has_any_site() {
                return;
            }
            let sites: Vec<usize> = mask
                .iter_sites()
                .filter(|&si| eligible.get(si).copied().unwrap_or(false))
                .collect();
            for (idx, &a) in sites.iter().enumerate() {
                for &b in &sites[idx + 1..] {
                    if sites_compatible(&self.site_field_writes[a], &self.site_field_writes[b]) {
                        uf.union(a, b);
                    }
                }
            }
        };
        for row in &self.local_sites {
            for &m in row {
                union_mask(m);
            }
        }
        for &m in &self.global_sites {
            union_mask(m);
        }
        for &m in &self.field_sites {
            union_mask(m);
        }
        for &m in &self.return_sites {
            union_mask(m);
        }
        for &m in &self.site_elem_sites {
            union_mask(m);
        }
        for row in &self.site_field_writes {
            for w in row {
                union_mask(w.sites);
            }
        }
        uf
    }

    fn collect_struct_seq_inits(&self, ns: usize) -> Vec<Vec<StrId>> {
        let mut out = vec![Vec::new(); ns];
        for (fi, f) in self.prog.funcs.iter().enumerate() {
            if self.func_reachable[fi] {
                scan_block_seq_struct_inits(&f.body, &mut out);
            }
        }
        out
    }

    fn build_shape_info(
        &self,
        comp: &[usize],
        seq_inits: &[Vec<StrId>],
        key_freq: &[usize],
    ) -> Option<StructShapeInfo> {
        let mut keys: Vec<StrId> = Vec::new();
        for &si in comp {
            for w in &self.site_field_writes[si] {
                if !keys.contains(&w.key) {
                    keys.push(w.key);
                }
            }
        }
        if keys.len() > MAX_STRUCT_FIELDS {
            return None;
        }
        keys.sort_by_key(|k| (std::cmp::Reverse(key_freq[k.0 as usize]), k.0));
        let shape_id = u16::try_from(self.struct_shapes.len()).ok()?;
        let mut fields = Vec::with_capacity(keys.len());
        let mut ptr_mask = 0_u64;
        for (idx, &k) in keys.iter().enumerate() {
            let fi = self.build_field_info(idx, k, comp, seq_inits);
            if fi.kind == FIELD_VAL {
                ptr_mask |= 1_u64 << idx;
            }
            fields.push(fi);
        }
        let byte_size = (STRUCT_FIELDS_OFF + keys.len() * PTR_ALIGN) as u32;
        Some(StructShapeInfo { shape_id, byte_size, ptr_mask, fields })
    }

    fn build_field_info(
        &self,
        slot_idx: usize,
        key: StrId,
        comp: &[usize],
        seq_inits: &[Vec<StrId>],
    ) -> StructFieldInfo {
        let mut joined = ValType::Unknown;
        let mut any_nil = self.unknown_field_write_keys[key.0 as usize];
        let mut all_init = true;
        for &si in comp {
            if let Some(w) = self.site_field_writes[si].iter().find(|e| e.key == key) {
                joined = joined.join(w.ty);
                any_nil |= w.maybe_nil_write;
                if !(w.in_ctor || seq_inits[si].contains(&key)) {
                    all_init = false;
                }
            } else {
                all_init = false;
            }
        }
        let always_init = all_init && !any_nil && joined != ValType::Unknown;
        let (kind, val_ty) = if always_init {
            let k = match joined {
                ValType::Int => FIELD_I64,
                ValType::Float => FIELD_F64,
                ValType::Bool => FIELD_BOOL,
                _ => FIELD_VAL,
            };
            (k, joined)
        } else if !self.meta_defined_keys[key.0 as usize]
            && matches!(joined, ValType::Int | ValType::IntOrNil)
        {
            (FIELD_I64_OPT, ValType::IntOrNil)
        } else {
            let ty = if joined == ValType::Unknown {
                ValType::Any
            } else {
                joined.join(ValType::Nil)
            };
            (FIELD_VAL, ty)
        };
        StructFieldInfo {
            key,
            offset: (STRUCT_FIELDS_OFF + slot_idx * PTR_ALIGN) as u16,
            kind,
            val_ty,
            always_init,
        }
    }

    pub(crate) fn refresh_struct_field_types(&mut self) {
        if self.struct_shapes.is_empty() {
            return;
        }
        let arr_kinds = self.compute_site_arr_kinds();
        let len_flags = if self.unknown_len_site {
            vec![true; self.site_uses_len.len()]
        } else {
            self.site_uses_len.clone()
        };
        let mut comp_by_shape = vec![Vec::new(); self.struct_shapes.len()];
        for (si, sid_opt) in self.site_struct_shape.iter().enumerate() {
            if let Some(sid) = sid_opt {
                comp_by_shape[*sid as usize].push(si);
            }
        }
        for (sid, comp) in comp_by_shape.iter().enumerate() {
            let mut fields = std::mem::take(&mut self.struct_shapes[sid].fields);
            for field in &mut fields {
                self.refresh_one_struct_field(field, comp, &arr_kinds, &len_flags);
            }
            self.struct_shapes[sid].fields = fields;
        }
    }

    fn refresh_one_struct_field(
        &self,
        field: &mut StructFieldInfo,
        comp: &[usize],
        arr_kinds: &[Option<u16>],
        len_flags: &[bool],
    ) {
        let mut joined = ValType::Unknown;
        let mut joined_sites = SiteMask::EMPTY;
        for &si in comp {
            if let Some(w) = self.site_field_writes[si].iter().find(|e| e.key == field.key) {
                joined = joined.join(w.ty);
                joined_sites = joined_sites.union(w.sites);
            }
        }
        let refined = if let Some(st_ty) = struct_type_for_sites(joined_sites, &self.site_struct_shape)
            && matches!(joined, ValType::Table | ValType::Unknown | ValType::Nil | ValType::Struct(..))
        {
            st_ty
        } else if let Some(arr_ty) = packed_type_for_sites(
            joined_sites,
            arr_kinds,
            len_flags,
            &self.site_arr_elem_id,
            &self.site_sized_key,
        ) && matches!(
            joined,
            ValType::Table | ValType::Unknown | ValType::Nil | ValType::Arr(..) | ValType::SizedArr(..)
        ) {
            arr_ty
        } else {
            joined
        };
        if refined != ValType::Unknown {
            field.val_ty = if field.always_init { refined } else { refined.join(ValType::Nil) };
        }
    }

    pub(crate) fn promote_struct_types(&mut self) {
        if self.struct_shapes.is_empty() {
            return;
        }
        for (fi, f) in self.prog.funcs.iter().enumerate() {
            for li in 0..f.num_locals {
                update_struct_slot(&mut self.local_types[fi][li], self.local_sites[fi][li], false, &self.site_struct_shape);
            }
        }
        for si in 0..self.prog.strings.len() {
            update_struct_slot(&mut self.field_types[si], self.field_sites[si], true, &self.site_struct_shape);
        }
        for gi in 0..self.prog.num_globals {
            update_struct_slot(&mut self.global_types[gi], self.global_sites[gi], true, &self.site_struct_shape);
        }
        for fi in 0..self.prog.funcs.len() {
            update_struct_slot(&mut self.func_returns[fi], self.return_sites[fi], false, &self.site_struct_shape);
        }
        for si in 0..self.prog.num_table_sites {
            update_struct_slot(&mut self.site_elem_types[si], self.site_elem_sites[si], true, &self.site_struct_shape);
        }
    }
}

fn update_struct_slot(slot: &mut ValType, mask: SiteMask, force_nil: bool, shapes: &[Option<u16>]) {
    let Some(ValType::Struct(sid, nil_flag)) = struct_type_for_sites(mask, shapes) else {
        return;
    };
    let next = ValType::Struct(sid, force_nil || nil_flag);
    if matches!(*slot, ValType::Table | ValType::Unknown | ValType::Nil | ValType::Struct(..)) {
        *slot = match *slot {
            ValType::Struct(cur_sid, cur_nil) if cur_sid == sid => ValType::Struct(cur_sid, cur_nil || next_nil(next)),
            ValType::Struct(..) => *slot,
            _ => next,
        };
    }
}

fn next_nil(ty: ValType) -> bool {
    matches!(ty, ValType::Struct(_, true))
}

fn struct_type_for_sites(mask: SiteMask, shapes: &[Option<u16>]) -> Option<ValType> {
    if !mask.has_any_site() || mask.is_mixed() {
        return None;
    }
    let mut chosen: Option<u16> = None;
    for si in mask.iter_sites() {
        let sid = shapes.get(si).copied().flatten()?;
        if chosen.is_some_and(|prev| prev != sid) {
            return None;
        }
        chosen = Some(sid);
    }
    chosen.map(|sid| ValType::Struct(sid, mask.has_nil()))
}

fn group_components(ns: usize, eligible: &[bool], uf: &mut UnionFind) -> Vec<Vec<usize>> {
    let mut groups = vec![Vec::new(); ns];
    for si in 0..ns {
        if eligible[si] {
            let root = uf.find(si);
            groups[root].push(si);
        }
    }
    groups.into_iter().filter(|g| !g.is_empty()).collect()
}

fn sites_compatible(
    a: &[crate::types_arrays::SiteFieldWrite],
    b: &[crate::types_arrays::SiteFieldWrite],
) -> bool {
    a.len() == b.len() && a.iter().all(|wa| b.iter().any(|wb| wb.key == wa.key))
}

fn scan_block_seq_struct_inits(b: &IrBlock, out: &mut [Vec<StrId>]) {
    for (idx, stmt) in b.stmts.iter().enumerate() {
        if let Some((lid, site)) = match_local_table_init(stmt) {
            collect_following_field_inits(&b.stmts[idx + 1..], lid, &mut out[site]);
        }
        recurse_nested_blocks(stmt, out);
    }
}

fn match_local_table_init(stmt: &IrStmt) -> Option<(LocalId, usize)> {
    let IrStmt::Local { locals, values } = stmt else {
        return None;
    };
    if locals.len() != 1 || values.len() != 1 {
        return None;
    }
    match &values[0] {
        IrExpr::Table { site, .. } => Some((locals[0], site.0 as usize)),
        IrExpr::Call(c)
            if c.method.is_none()
                && matches!(&*c.callee, IrExpr::BuiltinFn(BuiltinFn::Setmetatable))
                && c.args.len() == 2
                && !expr_mentions_local(&c.args[1], locals[0]) =>
        {
            match &c.args[0] {
                IrExpr::Table { site, .. } => Some((locals[0], site.0 as usize)),
                _ => None,
            }
        }
        _ => None,
    }
}

fn collect_following_field_inits(stmts: &[IrStmt], lid: LocalId, dst: &mut Vec<StrId>) {
    for s in stmts {
        match s {
            IrStmt::Assign { targets, values }
                if targets.len() == 1
                    && values.len() == 1
                    && !expr_mentions_local(&values[0], lid) =>
            {
                let IrLValue::Field { table: IrExpr::Local(l), key } = &targets[0] else {
                    break;
                };
                if *l != lid {
                    break;
                }
                if !dst.contains(key) {
                    dst.push(*key);
                }
            }
            IrStmt::Call(c)
                if c.method.is_none()
                    && matches!(&*c.callee, IrExpr::BuiltinFn(BuiltinFn::Setmetatable))
                    && c.args.len() == 2
                    && matches!(c.args[0], IrExpr::Local(l) if l == lid)
                    && !expr_mentions_local(&c.args[1], lid) => {}
            _ => break,
        }
    }
}

fn recurse_nested_blocks(stmt: &IrStmt, out: &mut [Vec<StrId>]) {
    match stmt {
        IrStmt::Do(ib)
        | IrStmt::While { body: ib, .. }
        | IrStmt::Repeat { body: ib, .. }
        | IrStmt::ForNum { body: ib, .. }
        | IrStmt::ForIn { body: ib, .. } => scan_block_seq_struct_inits(ib, out),
        IrStmt::If { branches, else_block } => {
            branches.iter().for_each(|(_, ib)| scan_block_seq_struct_inits(ib, out));
            if let Some(eb) = else_block {
                scan_block_seq_struct_inits(eb, out);
            }
        }
        _ => {}
    }
}
