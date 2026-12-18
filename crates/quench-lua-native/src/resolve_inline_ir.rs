//! Single-pass HIR callee summary, expression substitution, and statement remapping for inlining.

use quench_lua::ast::BinOp;

use crate::hir::*;
use crate::types::ProgramFacts;

const MAX_SPECIALIZED_SITES: usize = 480;

#[derive(Clone, Copy)]
pub(crate) enum UpvalRemap {
    CallerLocal(LocalId),
    CallerUpval(UpvalId, bool),
}

pub(crate) struct RemapEnv {
    pub(crate) local_map: Vec<LocalId>,
    pub(crate) upval_map: Vec<UpvalRemap>,
    pub(crate) ret_lid: Option<LocalId>,
}

pub(crate) struct ExprSubst<'a> {
    pub(crate) params: &'a [LocalId],
    pub(crate) eff_args: &'a [IrExpr],
    pub(crate) upval_map: &'a [UpvalRemap],
}

#[derive(Default)]
pub(crate) struct CalleeStats {
    pub(crate) stmt_count: usize,
    pub(crate) has_closures: bool,
    pub(crate) has_return_in_loop: bool,
    pub(crate) may_multi_ret: bool,
    pub(crate) calls_self: bool,
}

pub(crate) fn scan_callee(b: &IrBlock, fid: FuncId, facts: &ProgramFacts) -> CalleeStats {
    let mut stats = CalleeStats::default();
    scan_block(b, fid, facts, false, &mut stats);
    stats
}

fn scan_block(b: &IrBlock, fid: FuncId, facts: &ProgramFacts, in_loop: bool, st: &mut CalleeStats) {
    for s in &b.stmts {
        scan_stmt(s, fid, facts, in_loop, st);
    }
}

fn scan_stmt(s: &IrStmt, fid: FuncId, facts: &ProgramFacts, in_loop: bool, st: &mut CalleeStats) {
    st.stmt_count += 1;
    match s {
        IrStmt::Do(ib) => scan_block(ib, fid, facts, in_loop, st),
        IrStmt::Assign { targets, values } => {
            targets.iter().for_each(|lv| scan_lvalue(lv, fid, facts, st));
            values.iter().for_each(|e| scan_expr(e, fid, facts, st));
        }
        IrStmt::Local { values, .. } => values.iter().for_each(|e| scan_expr(e, fid, facts, st)),
        IrStmt::Return(vs) => {
            st.has_return_in_loop |= in_loop;
            st.may_multi_ret |= vs.len() != 1 || vs[0].is_call();
            vs.iter().for_each(|e| scan_expr(e, fid, facts, st));
        }
        IrStmt::Call(c) => scan_call(c, fid, facts, st),
        _ => scan_stmt_ctrl(s, fid, facts, in_loop, st),
    }
}

fn scan_stmt_ctrl(s: &IrStmt, fid: FuncId, facts: &ProgramFacts, in_loop: bool, st: &mut CalleeStats) {
    match s {
        IrStmt::If { branches, else_block } => {
            branches.iter().for_each(|(c, ib)| {
                scan_expr(c, fid, facts, st);
                scan_block(ib, fid, facts, in_loop, st);
            });
            if let Some(eb) = else_block {
                scan_block(eb, fid, facts, in_loop, st);
            }
        }
        IrStmt::While { cond, body } | IrStmt::Repeat { body, cond } => {
            scan_expr(cond, fid, facts, st);
            scan_block(body, fid, facts, true, st);
        }
        IrStmt::ForNum { start, stop, step, body, .. } => {
            [start, stop].into_iter().chain(step).for_each(|e| scan_expr(e, fid, facts, st));
            scan_block(body, fid, facts, true, st);
        }
        IrStmt::ForIn { iters, body, .. } => {
            iters.iter().for_each(|e| scan_expr(e, fid, facts, st));
            scan_block(body, fid, facts, true, st);
        }
        _ => {}
    }
}

fn scan_lvalue(lv: &IrLValue, fid: FuncId, facts: &ProgramFacts, st: &mut CalleeStats) {
    match lv {
        IrLValue::Field { table, .. } => scan_expr(table, fid, facts, st),
        IrLValue::Index { table, key } => {
            scan_expr(table, fid, facts, st);
            scan_expr(key, fid, facts, st);
        }
        _ => {}
    }
}

fn scan_call(c: &IrCall, fid: FuncId, facts: &ProgramFacts, st: &mut CalleeStats) {
    if facts.call_mono_target.get(c.id as usize).copied().flatten() == Some(fid) {
        st.calls_self = true;
    }
    scan_expr(&c.callee, fid, facts, st);
    c.args.iter().for_each(|a| scan_expr(a, fid, facts, st));
}

fn scan_expr(e: &IrExpr, fid: FuncId, facts: &ProgramFacts, st: &mut CalleeStats) {
    match e {
        IrExpr::Closure(cfid) => {
            st.has_closures = true;
            st.calls_self |= *cfid == fid;
        }
        IrExpr::Call(c) => scan_call(c, fid, facts, st),
        IrExpr::Unary { expr: i, .. } | IrExpr::Field { table: i, .. } => scan_expr(i, fid, facts, st),
        IrExpr::Binary { left, right, .. } | IrExpr::Index { table: left, key: right } => {
            scan_expr(left, fid, facts, st);
            scan_expr(right, fid, facts, st);
        }
        IrExpr::Table { fields, .. } => fields.iter().for_each(|f| match f {
            IrTableField::Positional(a) | IrTableField::Named(_, a) => scan_expr(a, fid, facts, st),
            IrTableField::Indexed(k, v) => {
                scan_expr(k, fid, facts, st);
                scan_expr(v, fid, facts, st);
            }
        }),
        _ => {}
    }
}

pub(crate) fn is_pure_atom(e: &IrExpr) -> bool {
    matches!(
        e,
        IrExpr::Nil
            | IrExpr::Bool(_)
            | IrExpr::Int(_)
            | IrExpr::Float(_)
            | IrExpr::Str(_)
            | IrExpr::Local(_)
            | IrExpr::BuiltinFn(_)
            | IrExpr::BuiltinLib(_)
            | IrExpr::Closure(_)
    )
}

pub(crate) fn is_pure_expr(e: &IrExpr) -> bool {
    match e {
        IrExpr::Upval(..) | IrExpr::Global(_) => true,
        IrExpr::Field { table, .. } => is_pure_expr(table),
        _ => is_pure_atom(e),
    }
}

pub(crate) fn block_always_returns(b: &IrBlock) -> bool {
    b.stmts.iter().any(stmt_always_returns)
}

fn stmt_always_returns(s: &IrStmt) -> bool {
    match s {
        IrStmt::Return(_) => true,
        IrStmt::Do(inner) => block_always_returns(inner),
        IrStmt::If { branches, else_block: Some(eb) } => {
            branches.iter().all(|(_, ib)| block_always_returns(ib)) && block_always_returns(eb)
        }
        _ => false,
    }
}

pub(crate) fn is_only_tail_return(b: &IrBlock) -> bool {
    let n = b.stmts.len();
    n == 0 || (!b.stmts[..n - 1].iter().any(stmt_has_return) && match &b.stmts[n - 1] {
        IrStmt::Return(_) => true,
        other => !stmt_has_return(other),
    })
}

fn stmt_has_return(s: &IrStmt) -> bool {
    match s {
        IrStmt::Return(_) => true,
        IrStmt::Do(b) | IrStmt::While { body: b, .. } | IrStmt::Repeat { body: b, .. } | IrStmt::ForNum { body: b, .. } | IrStmt::ForIn { body: b, .. } => {
            b.stmts.iter().any(stmt_has_return)
        }
        IrStmt::If { branches, else_block } => {
            branches.iter().any(|(_, b)| b.stmts.iter().any(stmt_has_return))
                || else_block.as_ref().is_some_and(|eb| eb.stmts.iter().any(stmt_has_return))
        }
        _ => false,
    }
}

pub(crate) fn is_strict_ltr_single_use(ret_expr: &IrExpr, params: &[LocalId], eff_args: &[IrExpr]) -> bool {
    let mut uses = vec![0_usize; params.len()];
    let mut max_seen: Option<usize> = None;
    scan_ltr_expr(ret_expr, params, eff_args, false, &mut uses, &mut max_seen)
        && eff_args.iter().enumerate().all(|(i, a)| is_pure_atom(a) || uses[i] == 1)
}

fn scan_ltr_expr(
    e: &IrExpr,
    params: &[LocalId],
    eff_args: &[IrExpr],
    conditional: bool,
    uses: &mut [usize],
    max_seen: &mut Option<usize>,
) -> bool {
    match e {
        IrExpr::Local(l) => {
            let Some(pidx) = params.iter().position(|p| *p == *l) else {
                return false;
            };
            uses[pidx] += 1;
            if eff_args.get(pidx).is_some_and(|a| !is_pure_atom(a)) {
                if conditional || uses[pidx] > 1 || max_seen.is_some_and(|m| pidx < m) {
                    return false;
                }
                *max_seen = Some(pidx);
            }
            true
        }
        IrExpr::Unary { expr: inner, .. } | IrExpr::Field { table: inner, .. } => {
            scan_ltr_expr(inner, params, eff_args, conditional, uses, max_seen)
        }
        IrExpr::Binary { op, left, right } => {
            let right_cond = conditional || matches!(op, BinOp::And | BinOp::Or);
            scan_ltr_expr(left, params, eff_args, conditional, uses, max_seen)
                && scan_ltr_expr(right, params, eff_args, right_cond, uses, max_seen)
        }
        IrExpr::Index { table, key } => {
            scan_ltr_expr(table, params, eff_args, conditional, uses, max_seen)
                && scan_ltr_expr(key, params, eff_args, conditional, uses, max_seen)
        }
        IrExpr::Call(c) => {
            scan_ltr_expr(&c.callee, params, eff_args, conditional, uses, max_seen)
                && c.args.iter().all(|a| scan_ltr_expr(a, params, eff_args, conditional, uses, max_seen))
        }
        IrExpr::Table { fields, .. } => fields.iter().all(|f| match f {
            IrTableField::Positional(a) | IrTableField::Named(_, a) => {
                scan_ltr_expr(a, params, eff_args, conditional, uses, max_seen)
            }
            IrTableField::Indexed(k, v) => {
                scan_ltr_expr(k, params, eff_args, conditional, uses, max_seen)
                    && scan_ltr_expr(v, params, eff_args, conditional, uses, max_seen)
            }
        }),
        _ => true,
    }
}

pub(crate) fn alloc_caller_local(prog: &mut ProgramHir, caller_fi: usize) -> LocalId {
    let f = &mut prog.funcs[caller_fi];
    let id = LocalId(f.num_locals as u32);
    f.num_locals += 1;
    f.local_captures.push(CaptureKind::None);
    f.local_reassigned.push(1);
    id
}

pub(crate) fn subst_expr(prog: &mut ProgramHir, subst: &ExprSubst<'_>, e: &IrExpr) -> IrExpr {
    match e {
        IrExpr::Local(l) => match subst.params.iter().position(|p| *p == *l) {
            Some(i) => subst.eff_args.get(i).cloned().unwrap_or(IrExpr::Nil),
            None => IrExpr::Local(*l),
        },
        IrExpr::Upval(u, _) => match subst.upval_map[u.0 as usize] {
            UpvalRemap::CallerLocal(lid) => IrExpr::Local(lid),
            UpvalRemap::CallerUpval(uid, b) => IrExpr::Upval(uid, b),
        },
        IrExpr::Unary { op, expr: inner } => IrExpr::Unary { op: *op, expr: Box::new(subst_expr(prog, subst, inner)) },
        IrExpr::Binary { op, left, right } => IrExpr::Binary {
            op: *op,
            left: Box::new(subst_expr(prog, subst, left)),
            right: Box::new(subst_expr(prog, subst, right)),
        },
        IrExpr::Field { table, key } => IrExpr::Field { table: Box::new(subst_expr(prog, subst, table)), key: *key },
        IrExpr::Index { table, key } => IrExpr::Index {
            table: Box::new(subst_expr(prog, subst, table)),
            key: Box::new(subst_expr(prog, subst, key)),
        },
        IrExpr::Call(c) => IrExpr::Call(IrCall {
            id: 0,
            callee: Box::new(subst_expr(prog, subst, &c.callee)),
            method: c.method,
            args: c.args.iter().map(|a| subst_expr(prog, subst, a)).collect(),
        }),
        IrExpr::Table { site, fields } => {
            let new_site = alloc_specialized_site(prog, *site);
            let new_fields = fields.iter().map(|f| match f {
                IrTableField::Positional(a) => IrTableField::Positional(subst_expr(prog, subst, a)),
                IrTableField::Named(k, a) => IrTableField::Named(*k, subst_expr(prog, subst, a)),
                IrTableField::Indexed(k, v) => IrTableField::Indexed(subst_expr(prog, subst, k), subst_expr(prog, subst, v)),
            }).collect();
            IrExpr::Table { site: new_site, fields: new_fields }
        }
        other => other.clone(),
    }
}

pub(crate) fn push_return_assign_stmts(
    prog: &mut ProgramHir,
    env: &RemapEnv,
    vs: &[IrExpr],
    emit_break: bool,
    out: &mut Vec<IrStmt>,
) {
    let remapped: Vec<IrExpr> = vs.iter().map(|e| remap_expr(prog, env, e)).collect();
    let extra: Vec<IrExpr> = remapped.iter().skip(1).filter(|e| !is_pure_expr(e)).cloned().collect();
    if let Some(rl) = env.ret_lid {
        let val = remapped.into_iter().next().unwrap_or(IrExpr::Nil);
        out.push(IrStmt::Assign { targets: vec![IrLValue::Local(rl)], values: vec![val] });
    } else if let Some(first) = remapped.into_iter().next()
        && !is_pure_expr(&first)
    {
        out.push(IrStmt::Local { locals: Vec::new(), values: vec![first] });
    }
    if !extra.is_empty() {
        out.push(IrStmt::Local { locals: Vec::new(), values: extra });
    }
    if emit_break {
        out.push(IrStmt::Break);
    }
}

pub(crate) fn remap_stmt(prog: &mut ProgramHir, env: &RemapEnv, s: &IrStmt, emit_break: bool) -> IrStmt {
    match s {
        IrStmt::Do(b) => IrStmt::Do(remap_block(prog, env, b, emit_break)),
        IrStmt::Assign { targets, values } => IrStmt::Assign {
            targets: targets.iter().map(|lv| remap_lvalue(prog, env, lv)).collect(),
            values: values.iter().map(|e| remap_expr(prog, env, e)).collect(),
        },
        IrStmt::Local { locals, values } => IrStmt::Local {
            locals: locals.iter().map(|l| env.local_map[l.0 as usize]).collect(),
            values: values.iter().map(|e| remap_expr(prog, env, e)).collect(),
        },
        IrStmt::Call(c) => IrStmt::Call(remap_call(prog, env, c)),
        IrStmt::Return(vs) => {
            let mut stmts = Vec::new();
            push_return_assign_stmts(prog, env, vs, emit_break, &mut stmts);
            IrStmt::Do(IrBlock { stmts })
        }
        _ => remap_stmt_ctrl(prog, env, s, emit_break),
    }
}

fn remap_stmt_ctrl(prog: &mut ProgramHir, env: &RemapEnv, s: &IrStmt, emit_break: bool) -> IrStmt {
    match s {
        IrStmt::If { branches, else_block } => IrStmt::If {
            branches: branches.iter().map(|(c, b)| (remap_expr(prog, env, c), remap_block(prog, env, b, emit_break))).collect(),
            else_block: else_block.as_ref().map(|eb| remap_block(prog, env, eb, emit_break)),
        },
        IrStmt::While { cond, body } => IrStmt::While { cond: remap_expr(prog, env, cond), body: remap_block(prog, env, body, emit_break) },
        IrStmt::Repeat { body, cond } => IrStmt::Repeat { body: remap_block(prog, env, body, emit_break), cond: remap_expr(prog, env, cond) },
        IrStmt::ForNum { var, start, stop, step, body } => IrStmt::ForNum {
            var: env.local_map[var.0 as usize],
            start: remap_expr(prog, env, start),
            stop: remap_expr(prog, env, stop),
            step: step.as_ref().map(|e| remap_expr(prog, env, e)),
            body: remap_block(prog, env, body, emit_break),
        },
        IrStmt::ForIn { vars, iters, body } => IrStmt::ForIn {
            vars: vars.iter().map(|v| env.local_map[v.0 as usize]).collect(),
            iters: iters.iter().map(|e| remap_expr(prog, env, e)).collect(),
            body: remap_block(prog, env, body, emit_break),
        },
        IrStmt::Break => IrStmt::Break,
        _ => unreachable!(),
    }
}

fn remap_block(prog: &mut ProgramHir, env: &RemapEnv, b: &IrBlock, emit_break: bool) -> IrBlock {
    IrBlock { stmts: b.stmts.iter().map(|s| remap_stmt(prog, env, s, emit_break)).collect() }
}

fn remap_lvalue(prog: &mut ProgramHir, env: &RemapEnv, lv: &IrLValue) -> IrLValue {
    match lv {
        IrLValue::Local(l) => IrLValue::Local(env.local_map[l.0 as usize]),
        IrLValue::Upval(u, _) => match env.upval_map[u.0 as usize] {
            UpvalRemap::CallerLocal(lid) => IrLValue::Local(lid),
            UpvalRemap::CallerUpval(uid, b) => IrLValue::Upval(uid, b),
        },
        IrLValue::Global(g) => IrLValue::Global(*g),
        IrLValue::Field { table, key } => IrLValue::Field { table: remap_expr(prog, env, table), key: *key },
        IrLValue::Index { table, key } => {
            IrLValue::Index { table: remap_expr(prog, env, table), key: Box::new(remap_expr(prog, env, key)) }
        }
    }
}

fn remap_call(prog: &mut ProgramHir, env: &RemapEnv, c: &IrCall) -> IrCall {
    IrCall {
        id: 0,
        callee: Box::new(remap_expr(prog, env, &c.callee)),
        method: c.method,
        args: c.args.iter().map(|a| remap_expr(prog, env, a)).collect(),
    }
}

fn remap_expr(prog: &mut ProgramHir, env: &RemapEnv, e: &IrExpr) -> IrExpr {
    match e {
        IrExpr::Local(l) => IrExpr::Local(env.local_map[l.0 as usize]),
        IrExpr::Upval(u, _) => match env.upval_map[u.0 as usize] {
            UpvalRemap::CallerLocal(lid) => IrExpr::Local(lid),
            UpvalRemap::CallerUpval(uid, b) => IrExpr::Upval(uid, b),
        },
        IrExpr::Unary { op, expr: inner } => IrExpr::Unary { op: *op, expr: Box::new(remap_expr(prog, env, inner)) },
        IrExpr::Binary { op, left, right } => IrExpr::Binary {
            op: *op,
            left: Box::new(remap_expr(prog, env, left)),
            right: Box::new(remap_expr(prog, env, right)),
        },
        IrExpr::Field { table, key } => IrExpr::Field { table: Box::new(remap_expr(prog, env, table)), key: *key },
        IrExpr::Index { table, key } => {
            IrExpr::Index { table: Box::new(remap_expr(prog, env, table)), key: Box::new(remap_expr(prog, env, key)) }
        }
        IrExpr::Call(c) => IrExpr::Call(remap_call(prog, env, c)),
        IrExpr::Table { site, fields } => {
            let new_site = alloc_specialized_site(prog, *site);
            let new_fields = fields.iter().map(|f| match f {
                IrTableField::Positional(a) => IrTableField::Positional(remap_expr(prog, env, a)),
                IrTableField::Named(k, a) => IrTableField::Named(*k, remap_expr(prog, env, a)),
                IrTableField::Indexed(k, v) => IrTableField::Indexed(remap_expr(prog, env, k), remap_expr(prog, env, v)),
            }).collect();
            IrExpr::Table { site: new_site, fields: new_fields }
        }
        other => other.clone(),
    }
}

fn alloc_specialized_site(prog: &mut ProgramHir, orig: TableSiteId) -> TableSiteId {
    if prog.num_table_sites < MAX_SPECIALIZED_SITES {
        let id = TableSiteId(prog.num_table_sites as u32);
        prog.num_table_sites += 1;
        id
    } else {
        orig
    }
}
