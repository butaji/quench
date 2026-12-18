//! Static specialization of bundled `__modules`/`__loaded`/`require` loaders and dead-module pruning.

use rustc_hash::FxHashMap;

use crate::hir::*;
use crate::resolve_clean::resolve_upval_root;

struct ModuleRig {
    mods_lid: LocalId,
    loaded_lid: LocalId,
    req_lid: LocalId,
    req_fid: usize,
    mods_map: FxHashMap<StrId, FuncId>,
    loaded_init: FxHashMap<StrId, IrExpr>,
}

struct UsageScan {
    ok: bool,
    needed_mods: Vec<(StrId, FuncId)>,
    seen_funcs: Vec<bool>,
    work: Vec<usize>,
}

pub(crate) fn optimize_modules(prog: &mut ProgramHir) {
    if let Some(rig) = detect_module_rig(prog)
        && let Some(needed_mods) = verify_and_collect_needed(prog, &rig)
    {
        apply_module_specialization(prog, &rig, &needed_mods);
    }
}

fn detect_module_rig(prog: &ProgramHir) -> Option<ModuleRig> {
    let f0 = prog.funcs.first()?;
    let (mods_lid, loaded_lid, loaded_init) = find_mods_and_loaded_tables(f0)?;
    let (req_lid, req_fid) = find_req_closure(prog, f0, mods_lid, loaded_lid)?;
    let mut mods_map = FxHashMap::default();
    for s in &f0.body.stmts {
        if let Some((k, fid)) = match_mod_assign(s, mods_lid) {
            if mods_map.insert(k, fid).is_some() {
                return None;
            }
        }
    }
    (!mods_map.is_empty()).then_some(ModuleRig {
        mods_lid,
        loaded_lid,
        req_lid,
        req_fid,
        mods_map,
        loaded_init,
    })
}

fn find_mods_and_loaded_tables(
    f0: &FuncHir,
) -> Option<(LocalId, LocalId, FxHashMap<StrId, IrExpr>)> {
    let mut mods_lid = None;
    let mut loaded_lid = None;
    let mut loaded_init = FxHashMap::default();
    for s in &f0.body.stmts {
        let IrStmt::Local { locals, values } = s else {
            continue;
        };
        for (i, lid) in locals.iter().enumerate() {
            if f0.local_reassigned[lid.0 as usize] != 0 {
                continue;
            }
            let Some(IrExpr::Table { fields, .. }) = values.get(i) else {
                continue;
            };
            if fields.is_empty() && mods_lid.is_none() {
                mods_lid = Some(*lid);
            } else if fields_all_pure_named(fields) && loaded_lid.is_none() {
                loaded_lid = Some(*lid);
                for f in fields {
                    if let IrTableField::Named(k, e) = f {
                        loaded_init.insert(*k, e.clone());
                    }
                }
            }
        }
    }
    Some((mods_lid?, loaded_lid?, loaded_init))
}

fn fields_all_pure_named(fields: &[IrTableField]) -> bool {
    fields.iter().all(|f| {
        matches!(
            f,
            IrTableField::Named(
                _,
                IrExpr::Nil
                    | IrExpr::Bool(_)
                    | IrExpr::Int(_)
                    | IrExpr::Float(_)
                    | IrExpr::Str(_)
                    | IrExpr::BuiltinFn(_)
                    | IrExpr::BuiltinLib(_)
            )
        )
    })
}

fn find_req_closure(
    prog: &ProgramHir,
    f0: &FuncHir,
    mods_lid: LocalId,
    loaded_lid: LocalId,
) -> Option<(LocalId, usize)> {
    for s in &f0.body.stmts {
        let IrStmt::Local { locals, values } = s else {
            continue;
        };
        for (i, lid) in locals.iter().enumerate() {
            if f0.local_reassigned[lid.0 as usize] != 0 {
                continue;
            }
            if let Some(IrExpr::Closure(fid)) = values.get(i) {
                let fi = fid.0 as usize;
                if matches_req_body(prog, fi, mods_lid, loaded_lid) {
                    return Some((*lid, fi));
                }
            }
        }
    }
    None
}

fn matches_req_body(
    prog: &ProgramHir,
    fi: usize,
    mods_lid: LocalId,
    loaded_lid: LocalId,
) -> bool {
    let f = &prog.funcs[fi];
    if f.params.len() != 1 || f.body.stmts.len() != 3 {
        return false;
    }
    let p0 = f.params[0];
    let IrStmt::Local { locals: v_locs, values: v_vals } = &f.body.stmts[0] else {
        return false;
    };
    if v_locs.len() != 1 || v_vals.len() != 1 {
        return false;
    }
    let val_lid = v_locs[0];
    let loaded_read = matches!(
        &v_vals[0],
        IrExpr::Index { table, key }
            if matches!(&**table, IrExpr::Upval(u, _) if resolve_upval_root(prog, fi, *u) == Some((0, loaded_lid.0 as usize)))
            && matches!(&**key, IrExpr::Local(k) if *k == p0)
    );
    if !loaded_read {
        return false;
    }
    matches_req_if_and_return(prog, fi, mods_lid, loaded_lid, p0, val_lid)
}

fn matches_req_if_and_return(
    prog: &ProgramHir,
    fi: usize,
    mods_lid: LocalId,
    loaded_lid: LocalId,
    p0: LocalId,
    val_lid: LocalId,
) -> bool {
    let f = &prog.funcs[fi];
    let IrStmt::If { branches, else_block } = &f.body.stmts[1] else {
        return false;
    };
    let else_empty = else_block.as_ref().is_none_or(|b| b.stmts.is_empty());
    if branches.len() != 1 || !else_empty || !is_eq_nil(&branches[0].0, val_lid) {
        return false;
    }
    let inner = &branches[0].1.stmts;
    if inner.len() != 4 {
        return false;
    }
    let ld_lid = match &inner[0] {
        IrStmt::Local { locals, values } if locals.len() == 1 && values.len() == 1 => {
            if !matches!(
                &values[0],
                IrExpr::Index { table, key }
                    if matches!(&**table, IrExpr::Upval(u, _) if resolve_upval_root(prog, fi, *u) == Some((0, mods_lid.0 as usize)))
                    && matches!(&**key, IrExpr::Local(k) if *k == p0)
            ) {
                return false;
            }
            locals[0]
        }
        _ => return false,
    };
    let err_ok = matches!(
        &inner[1],
        IrStmt::If { branches: b2, else_block: e2 }
            if e2.as_ref().is_none_or(|b| b.stmts.is_empty())
            && b2.len() == 1
            && is_eq_nil(&b2[0].0, ld_lid)
            && matches!(b2[0].1.stmts.as_slice(), [IrStmt::Call(IrCall { callee, .. })] if matches!(&**callee, IrExpr::BuiltinFn(BuiltinFn::Error)))
    );
    let call_ok = matches!(
        &inner[2],
        IrStmt::Assign { targets, values }
            if matches!(targets.as_slice(), [IrLValue::Local(t)] if *t == val_lid)
            && matches!(values.as_slice(), [IrExpr::Call(IrCall { callee, method: None, args, .. })]
                if args.is_empty() && matches!(&**callee, IrExpr::Local(l) if *l == ld_lid))
    );
    let cache_ok = matches!(
        &inner[3],
        IrStmt::Assign { targets, values }
            if matches!(values.as_slice(), [IrExpr::Local(v)] if *v == val_lid)
            && matches!(targets.as_slice(), [IrLValue::Index { table: IrExpr::Upval(u, _), key }]
                if resolve_upval_root(prog, fi, *u) == Some((0, loaded_lid.0 as usize))
                && matches!(&**key, IrExpr::Local(k) if *k == p0))
    );
    let ret_ok = matches!(
        &f.body.stmts[2],
        IrStmt::Return(vs) if matches!(vs.as_slice(), [IrExpr::Local(v)] if *v == val_lid)
    );
    err_ok && call_ok && cache_ok && ret_ok
}

fn is_eq_nil(expr: &IrExpr, lid: LocalId) -> bool {
    let IrExpr::Binary { op: quench_lua::ast::BinOp::Eq, left, right } = expr else {
        return false;
    };
    matches!((&**left, &**right), (IrExpr::Local(l), IrExpr::Nil) | (IrExpr::Nil, IrExpr::Local(l)) if *l == lid)
}

fn match_mod_assign(stmt: &IrStmt, mods_lid: LocalId) -> Option<(StrId, FuncId)> {
    let IrStmt::Assign { targets, values } = stmt else {
        return None;
    };
    if let ([IrLValue::Field { table: IrExpr::Local(l), key }], [IrExpr::Closure(fid)]) =
        (targets.as_slice(), values.as_slice())
        && *l == mods_lid
    {
        Some((*key, *fid))
    } else {
        None
    }
}

fn verify_and_collect_needed(prog: &ProgramHir, rig: &ModuleRig) -> Option<Vec<(StrId, FuncId)>> {
    let mut scan = UsageScan {
        ok: true,
        needed_mods: Vec::new(),
        seen_funcs: vec![false; prog.funcs.len()],
        work: vec![0],
    };
    scan.seen_funcs[0] = true;
    while let Some(fidx) = scan.work.pop() {
        if fidx == rig.req_fid {
            scan.ok = false;
            break;
        }
        scan_block_uses(prog, fidx, rig, &prog.funcs[fidx].body, &mut scan);
        if !scan.ok {
            return None;
        }
    }
    Some(scan.needed_mods)
}

fn is_root_ref(prog: &ProgramHir, fidx: usize, expr: &IrExpr, target: LocalId) -> bool {
    match expr {
        IrExpr::Local(l) => fidx == 0 && *l == target,
        IrExpr::Upval(u, _) => resolve_upval_root(prog, fidx, *u) == Some((0, target.0 as usize)),
        _ => false,
    }
}

fn is_forbidden_ref(prog: &ProgramHir, fidx: usize, expr: &IrExpr, rig: &ModuleRig) -> bool {
    is_root_ref(prog, fidx, expr, rig.mods_lid)
        || is_root_ref(prog, fidx, expr, rig.loaded_lid)
        || is_root_ref(prog, fidx, expr, rig.req_lid)
}

fn match_pcall_missing_req(
    prog: &ProgramHir,
    fidx: usize,
    rig: &ModuleRig,
    values: &[IrExpr],
) -> Option<StrId> {
    let [IrExpr::Call(call)] = values else {
        return None;
    };
    if call.method.is_some()
        || !matches!(&*call.callee, IrExpr::BuiltinFn(BuiltinFn::Pcall))
        || call.args.len() != 2
        || !is_root_ref(prog, fidx, &call.args[0], rig.req_lid)
    {
        return None;
    }
    let IrExpr::Str(k) = call.args[1] else {
        return None;
    };
    (!rig.mods_map.contains_key(&k) && !rig.loaded_init.contains_key(&k)).then_some(k)
}

fn scan_block_uses(
    prog: &ProgramHir,
    fidx: usize,
    rig: &ModuleRig,
    block: &IrBlock,
    scan: &mut UsageScan,
) {
    for stmt in &block.stmts {
        if fidx == 0 && match_mod_assign(stmt, rig.mods_lid).is_some() {
            continue;
        }
        scan_stmt_uses(prog, fidx, rig, stmt, scan);
        if !scan.ok {
            return;
        }
    }
}

fn scan_stmt_uses(
    prog: &ProgramHir,
    fidx: usize,
    rig: &ModuleRig,
    stmt: &IrStmt,
    scan: &mut UsageScan,
) {
    match stmt {
        IrStmt::Do(b) => scan_block_uses(prog, fidx, rig, b, scan),
        IrStmt::Local { locals, values } => {
            if match_pcall_missing_req(prog, fidx, rig, values).is_none() {
                for (i, e) in values.iter().enumerate() {
                    let skip = fidx == 0
                        && matches!(
                            locals.get(i),
                            Some(&l) if l == rig.mods_lid || l == rig.loaded_lid || l == rig.req_lid
                        );
                    if !skip {
                        scan_expr_uses(prog, fidx, rig, e, scan);
                    }
                }
            }
        }
        IrStmt::Assign { targets, values } => {
            for lv in targets {
                scan_lval_uses(prog, fidx, rig, lv, scan);
            }
            if match_pcall_missing_req(prog, fidx, rig, values).is_none() {
                values.iter().for_each(|e| scan_expr_uses(prog, fidx, rig, e, scan));
            }
        }
        IrStmt::Return(vs) => vs.iter().for_each(|e| scan_expr_uses(prog, fidx, rig, e, scan)),
        IrStmt::Call(c) => scan_call_uses(prog, fidx, rig, c, scan),
        IrStmt::If { branches, else_block } => {
            for (c, b) in branches {
                scan_expr_uses(prog, fidx, rig, c, scan);
                scan_block_uses(prog, fidx, rig, b, scan);
            }
            if let Some(eb) = else_block {
                scan_block_uses(prog, fidx, rig, eb, scan);
            }
        }
        IrStmt::While { cond, body } | IrStmt::Repeat { body, cond } => {
            scan_expr_uses(prog, fidx, rig, cond, scan);
            scan_block_uses(prog, fidx, rig, body, scan);
        }
        IrStmt::ForNum { start, stop, step, body, .. } => {
            scan_expr_uses(prog, fidx, rig, start, scan);
            scan_expr_uses(prog, fidx, rig, stop, scan);
            if let Some(s) = step {
                scan_expr_uses(prog, fidx, rig, s, scan);
            }
            scan_block_uses(prog, fidx, rig, body, scan);
        }
        IrStmt::ForIn { iters, body, .. } => {
            iters.iter().for_each(|e| scan_expr_uses(prog, fidx, rig, e, scan));
            scan_block_uses(prog, fidx, rig, body, scan);
        }
        IrStmt::Break => {}
    }
}

fn scan_lval_uses(
    prog: &ProgramHir,
    fidx: usize,
    rig: &ModuleRig,
    lv: &IrLValue,
    scan: &mut UsageScan,
) {
    match lv {
        IrLValue::Upval(u, _) => {
            if matches!(
                resolve_upval_root(prog, fidx, *u),
                Some((0, rl)) if rl == rig.mods_lid.0 as usize || rl == rig.loaded_lid.0 as usize || rl == rig.req_lid.0 as usize
            ) {
                scan.ok = false;
            }
        }
        IrLValue::Field { table, .. } => scan_expr_uses(prog, fidx, rig, table, scan),
        IrLValue::Index { table, key } => {
            scan_expr_uses(prog, fidx, rig, table, scan);
            scan_expr_uses(prog, fidx, rig, key, scan);
        }
        IrLValue::Local(_) | IrLValue::Global(_) => {}
    }
}

fn scan_call_uses(
    prog: &ProgramHir,
    fidx: usize,
    rig: &ModuleRig,
    call: &IrCall,
    scan: &mut UsageScan,
) {
    if call.method.is_none() && is_root_ref(prog, fidx, &call.callee, rig.req_lid) {
        if let [IrExpr::Str(k)] = call.args.as_slice() {
            if let Some(&fid) = rig.mods_map.get(k) {
                if !scan.seen_funcs[fid.0 as usize] {
                    scan.seen_funcs[fid.0 as usize] = true;
                    scan.work.push(fid.0 as usize);
                    scan.needed_mods.push((*k, fid));
                }
                return;
            }
            if rig.loaded_init.contains_key(k) {
                return;
            }
        }
        scan.ok = false;
        return;
    }
    scan_expr_uses(prog, fidx, rig, &call.callee, scan);
    call.args.iter().for_each(|e| scan_expr_uses(prog, fidx, rig, e, scan));
}

fn scan_expr_uses(
    prog: &ProgramHir,
    fidx: usize,
    rig: &ModuleRig,
    expr: &IrExpr,
    scan: &mut UsageScan,
) {
    if !scan.ok {
        return;
    }
    if is_forbidden_ref(prog, fidx, expr, rig) {
        scan.ok = false;
        return;
    }
    match expr {
        IrExpr::Closure(fid) => {
            let idx = fid.0 as usize;
            if !scan.seen_funcs[idx] {
                scan.seen_funcs[idx] = true;
                scan.work.push(idx);
            }
        }
        IrExpr::Unary { expr: inner, .. } | IrExpr::Field { table: inner, .. } => {
            scan_expr_uses(prog, fidx, rig, inner, scan);
        }
        IrExpr::Binary { left, right, .. } | IrExpr::Index { table: left, key: right } => {
            scan_expr_uses(prog, fidx, rig, left, scan);
            scan_expr_uses(prog, fidx, rig, right, scan);
        }
        IrExpr::Call(c) => scan_call_uses(prog, fidx, rig, c, scan),
        IrExpr::Table { fields, .. } => {
            for f in fields {
                match f {
                    IrTableField::Positional(e) | IrTableField::Named(_, e) => {
                        scan_expr_uses(prog, fidx, rig, e, scan);
                    }
                    IrTableField::Indexed(k, v) => {
                        scan_expr_uses(prog, fidx, rig, k, scan);
                        scan_expr_uses(prog, fidx, rig, v, scan);
                    }
                }
            }
        }
        _ => {}
    }
}

fn apply_module_specialization(
    prog: &mut ProgramHir,
    rig: &ModuleRig,
    needed_mods: &[(StrId, FuncId)],
) {
    let mut helpers = FxHashMap::default();
    for &(k, loader_fid) in needed_mods {
        let gid = GlobalId(prog.num_globals as u32);
        prog.num_globals += 1;
        prog.global_names.push(format!("__mod_{}", k.0));
        prog.global_mutated.push(1);
        let helper_fid = FuncId(prog.funcs.len() as u32);
        let body = build_module_helper_body(gid, loader_fid);
        prog.funcs.push(FuncHir {
            id: helper_fid,
            parent: None,
            params: Vec::new(),
            num_locals: 1,
            local_captures: vec![CaptureKind::None],
            local_reassigned: vec![0],
            upvals: Vec::new(),
            body,
        });
        helpers.insert(k, helper_fid);
    }
    let old_fn_count = prog.funcs.len() - needed_mods.len();
    for fidx in 0..old_fn_count {
        if fidx == rig.req_fid {
            continue;
        }
        let mut body = std::mem::replace(&mut prog.funcs[fidx].body, IrBlock { stmts: Vec::new() });
        rewrite_block(prog, fidx, rig, &helpers, &mut body);
        prog.funcs[fidx].body = body;
    }
    clean_f0_rig(prog, rig);
}

fn build_module_helper_body(gid: GlobalId, loader_fid: FuncId) -> IrBlock {
    let cond = IrExpr::Binary {
        op: quench_lua::ast::BinOp::Ne,
        left: Box::new(IrExpr::Global(gid)),
        right: Box::new(IrExpr::Nil),
    };
    let then_blk = IrBlock {
        stmts: vec![IrStmt::Return(vec![IrExpr::Global(gid)])],
    };
    let init_call = IrExpr::Call(IrCall {
        id: 0,
        callee: Box::new(IrExpr::Closure(loader_fid)),
        method: None,
        args: Vec::new(),
    });
    let lid = LocalId(0);
    IrBlock {
        stmts: vec![
            IrStmt::If { branches: vec![(cond, then_blk)], else_block: None },
            IrStmt::Local { locals: vec![lid], values: vec![init_call] },
            IrStmt::Assign { targets: vec![IrLValue::Global(gid)], values: vec![IrExpr::Local(lid)] },
            IrStmt::Return(vec![IrExpr::Local(lid)]),
        ],
    }
}

fn intern_missing_msg(prog: &mut ProgramHir, key: StrId) -> StrId {
    let mut bytes = b"module not found: ".to_vec();
    bytes.extend_from_slice(&prog.strings[key.0 as usize]);
    if let Some(pos) = prog.strings.iter().position(|s| s == &bytes) {
        return StrId(pos as u32);
    }
    let id = StrId(prog.strings.len() as u32);
    prog.strings.push(bytes);
    id
}

fn rewrite_block(
    prog: &mut ProgramHir,
    fidx: usize,
    rig: &ModuleRig,
    helpers: &FxHashMap<StrId, FuncId>,
    block: &mut IrBlock,
) {
    for s in &mut block.stmts {
        rewrite_stmt(prog, fidx, rig, helpers, s);
    }
}

fn rewrite_stmt(
    prog: &mut ProgramHir,
    fidx: usize,
    rig: &ModuleRig,
    helpers: &FxHashMap<StrId, FuncId>,
    stmt: &mut IrStmt,
) {
    match stmt {
        IrStmt::Do(b) => rewrite_block(prog, fidx, rig, helpers, b),
        IrStmt::Local { locals, values } => {
            if let Some(missing_k) = match_pcall_missing_req(prog, fidx, rig, values) {
                let err_sid = intern_missing_msg(prog, missing_k);
                let mut repl = vec![IrExpr::Bool(false), IrExpr::Str(err_sid)];
                repl.truncate(locals.len());
                *values = repl;
                return;
            }
            values.iter_mut().for_each(|e| rewrite_expr(prog, fidx, rig, helpers, e));
        }
        IrStmt::Assign { targets, values } => {
            for lv in targets.iter_mut() {
                rewrite_lvalue(prog, fidx, rig, helpers, lv);
            }
            if let Some(missing_k) = match_pcall_missing_req(prog, fidx, rig, values) {
                let err_sid = intern_missing_msg(prog, missing_k);
                let mut repl = vec![IrExpr::Bool(false), IrExpr::Str(err_sid)];
                repl.truncate(targets.len());
                *values = repl;
                return;
            }
            values.iter_mut().for_each(|e| rewrite_expr(prog, fidx, rig, helpers, e));
        }
        IrStmt::Return(vs) => vs.iter_mut().for_each(|e| rewrite_expr(prog, fidx, rig, helpers, e)),
        IrStmt::Call(c) => rewrite_call(prog, fidx, rig, helpers, c),
        IrStmt::If { branches, else_block } => {
            for (c, b) in branches {
                rewrite_expr(prog, fidx, rig, helpers, c);
                rewrite_block(prog, fidx, rig, helpers, b);
            }
            if let Some(eb) = else_block {
                rewrite_block(prog, fidx, rig, helpers, eb);
            }
        }
        IrStmt::While { cond, body } | IrStmt::Repeat { body, cond } => {
            rewrite_expr(prog, fidx, rig, helpers, cond);
            rewrite_block(prog, fidx, rig, helpers, body);
        }
        IrStmt::ForNum { start, stop, step, body, .. } => {
            rewrite_expr(prog, fidx, rig, helpers, start);
            rewrite_expr(prog, fidx, rig, helpers, stop);
            if let Some(s) = step {
                rewrite_expr(prog, fidx, rig, helpers, s);
            }
            rewrite_block(prog, fidx, rig, helpers, body);
        }
        IrStmt::ForIn { iters, body, .. } => {
            iters.iter_mut().for_each(|e| rewrite_expr(prog, fidx, rig, helpers, e));
            rewrite_block(prog, fidx, rig, helpers, body);
        }
        IrStmt::Break => {}
    }
}

fn rewrite_lvalue(
    prog: &mut ProgramHir,
    fidx: usize,
    rig: &ModuleRig,
    helpers: &FxHashMap<StrId, FuncId>,
    lv: &mut IrLValue,
) {
    match lv {
        IrLValue::Field { table, .. } => rewrite_expr(prog, fidx, rig, helpers, table),
        IrLValue::Index { table, key } => {
            rewrite_expr(prog, fidx, rig, helpers, table);
            rewrite_expr(prog, fidx, rig, helpers, key);
        }
        _ => {}
    }
}

fn rewrite_call(
    prog: &mut ProgramHir,
    fidx: usize,
    rig: &ModuleRig,
    helpers: &FxHashMap<StrId, FuncId>,
    call: &mut IrCall,
) {
    rewrite_expr(prog, fidx, rig, helpers, &mut call.callee);
    call.args.iter_mut().for_each(|e| rewrite_expr(prog, fidx, rig, helpers, e));
}

fn rewrite_expr(
    prog: &mut ProgramHir,
    fidx: usize,
    rig: &ModuleRig,
    helpers: &FxHashMap<StrId, FuncId>,
    expr: &mut IrExpr,
) {
    if let IrExpr::Call(call) = expr
        && call.method.is_none()
        && is_root_ref(prog, fidx, &call.callee, rig.req_lid)
        && let [IrExpr::Str(k)] = call.args.as_slice()
    {
        if let Some(init) = rig.loaded_init.get(k) {
            *expr = init.clone();
            return;
        }
        if let Some(&hfid) = helpers.get(k) {
            *expr = IrExpr::Call(IrCall {
                id: 0,
                callee: Box::new(IrExpr::Closure(hfid)),
                method: None,
                args: Vec::new(),
            });
            return;
        }
    }
    match expr {
        IrExpr::Unary { expr: inner, .. } | IrExpr::Field { table: inner, .. } => {
            rewrite_expr(prog, fidx, rig, helpers, inner);
        }
        IrExpr::Binary { left, right, .. } | IrExpr::Index { table: left, key: right } => {
            rewrite_expr(prog, fidx, rig, helpers, left);
            rewrite_expr(prog, fidx, rig, helpers, right);
        }
        IrExpr::Call(c) => rewrite_call(prog, fidx, rig, helpers, c),
        IrExpr::Table { fields, .. } => {
            for f in fields {
                match f {
                    IrTableField::Positional(e) | IrTableField::Named(_, e) => {
                        rewrite_expr(prog, fidx, rig, helpers, e);
                    }
                    IrTableField::Indexed(k, v) => {
                        rewrite_expr(prog, fidx, rig, helpers, k);
                        rewrite_expr(prog, fidx, rig, helpers, v);
                    }
                }
            }
        }
        _ => {}
    }
}

fn clean_f0_rig(prog: &mut ProgramHir, rig: &ModuleRig) {
    let f0 = &mut prog.funcs[0];
    f0.body.stmts.retain(|s| match_mod_assign(s, rig.mods_lid).is_none());
    for s in &mut f0.body.stmts {
        if let IrStmt::Local { locals, values } = s {
            for (i, lid) in locals.iter().enumerate() {
                if (*lid == rig.mods_lid || *lid == rig.loaded_lid || *lid == rig.req_lid)
                    && let Some(slot) = values.get_mut(i)
                {
                    *slot = IrExpr::Nil;
                }
            }
        }
    }
}
