//! Bounded HIR small-function and monomorphic-method inlining across direct and guarded calls.

use quench_lua::ast::BinOp;

use crate::hir::*;
use crate::resolve_inline_ir::*;
use crate::types::ProgramFacts;

pub(crate) const MAX_INLINE_ROUNDS: usize = 2;
const MAX_CALLEE_STMTS: usize = 24;
const MAX_CALLER_STMTS: usize = 200;
const MAX_TOTAL_INLINED_STMTS: usize = 500;

struct InlineTarget {
    fid: FuncId,
    guard: bool,
    umap: Vec<UpvalRemap>,
    stats: CalleeStats,
}

pub(crate) fn inline_small_calls(prog: &mut ProgramHir, facts: &ProgramFacts) -> bool {
    let mut budget = MAX_TOTAL_INLINED_STMTS;
    let mut changed = false;
    for caller_fi in 0..prog.funcs.len() {
        if budget == 0 || !facts.func_reachable[caller_fi] {
            continue;
        }
        if prog.funcs[caller_fi].body.stmts.len() > MAX_CALLER_STMTS {
            continue;
        }
        let mut body = std::mem::take(&mut prog.funcs[caller_fi].body);
        changed |= inline_in_block(prog, facts, caller_fi, &mut body, &mut budget);
        prog.funcs[caller_fi].body = body;
    }
    changed
}

fn build_upval_remap(prog: &ProgramHir, caller_fi: usize, callee_fi: usize) -> Option<Vec<UpvalRemap>> {
    let callee = &prog.funcs[callee_fi];
    let caller = &prog.funcs[caller_fi];
    if callee.upvals.is_empty() {
        return Some(Vec::new());
    }
    let mut out = Vec::with_capacity(callee.upvals.len());
    if callee.parent == Some(caller_fi) {
        for cap in &callee.upvals {
            let entry = if !cap.from_parent_upval {
                UpvalRemap::CallerLocal(LocalId(cap.source_index))
            } else {
                UpvalRemap::CallerUpval(UpvalId(cap.source_index), caller.upvals[cap.source_index as usize].is_box)
            };
            out.push(entry);
        }
        return Some(out);
    }
    if callee.parent == caller.parent && callee.parent.is_some() {
        for cap in &callee.upvals {
            let cu = caller
                .upvals
                .iter()
                .position(|u| u.from_parent_upval == cap.from_parent_upval && u.source_index == cap.source_index)?;
            out.push(UpvalRemap::CallerUpval(UpvalId(cu as u32), caller.upvals[cu].is_box));
        }
        return Some(out);
    }
    None
}

fn resolve_inline_target(
    prog: &ProgramHir,
    facts: &ProgramFacts,
    caller_fi: usize,
    call: &IrCall,
) -> Option<InlineTarget> {
    let id = call.id as usize;
    let fid = *facts.call_mono_target.get(id)?.as_ref()?;
    let guard = if call.method.is_some() {
        if facts.call_direct_no_pic[id] {
            false
        } else if facts.call_all_sites_mono[id] {
            true
        } else {
            return None;
        }
    } else if matches!(&*call.callee, IrExpr::Closure(_) | IrExpr::Local(_) | IrExpr::Global(_) | IrExpr::Upval(..)) {
        facts.call_direct_no_pic[id].then_some(false)?
    } else if let IrExpr::Field { table, .. } = &*call.callee {
        (facts.call_direct_no_pic[id] && is_pure_expr(table)).then_some(false)?
    } else {
        return None;
    };
    let callee_fi = fid.0 as usize;
    if callee_fi == caller_fi || callee_fi == 0 {
        return None;
    }
    let callee = prog.funcs.get(callee_fi)?;
    let eff_len = call.args.len() + usize::from(call.method.is_some());
    if eff_len > callee.params.len()
        || (eff_len < callee.params.len() && call.args.last().is_some_and(IrExpr::is_call))
    {
        return None;
    }
    let stats = scan_callee(&callee.body, fid, facts);
    if stats.has_closures || stats.has_return_in_loop || stats.stmt_count > MAX_CALLEE_STMTS || stats.calls_self {
        return None;
    }
    let umap = build_upval_remap(prog, caller_fi, callee_fi)?;
    Some(InlineTarget { fid, guard, umap, stats })
}

fn inline_in_block(
    prog: &mut ProgramHir,
    facts: &ProgramFacts,
    caller_fi: usize,
    block: &mut IrBlock,
    budget: &mut usize,
) -> bool {
    let orig = std::mem::take(&mut block.stmts);
    let mut out = Vec::with_capacity(orig.len());
    let mut changed = false;
    for mut s in orig {
        changed |= inline_exprs_in_stmt(prog, facts, caller_fi, &mut s, budget);
        inline_nested_stmt_blocks(prog, facts, caller_fi, &mut s, budget, &mut changed);
        if *budget == 0 {
            out.push(s);
        } else if try_inline_stmt(prog, facts, caller_fi, s, &mut out, budget) {
            changed = true;
        }
    }
    block.stmts = out;
    changed
}

fn inline_nested_stmt_blocks(
    prog: &mut ProgramHir,
    facts: &ProgramFacts,
    caller_fi: usize,
    s: &mut IrStmt,
    budget: &mut usize,
    changed: &mut bool,
) {
    match s {
        IrStmt::Do(b) | IrStmt::While { body: b, .. } | IrStmt::Repeat { body: b, .. } | IrStmt::ForNum { body: b, .. } | IrStmt::ForIn { body: b, .. } => {
            *changed |= inline_in_block(prog, facts, caller_fi, b, budget);
        }
        IrStmt::If { branches, else_block } => {
            branches.iter_mut().for_each(|(_, b)| *changed |= inline_in_block(prog, facts, caller_fi, b, budget));
            if let Some(eb) = else_block {
                *changed |= inline_in_block(prog, facts, caller_fi, eb, budget);
            }
        }
        _ => {}
    }
}

fn try_inline_stmt(
    prog: &mut ProgramHir,
    facts: &ProgramFacts,
    caller_fi: usize,
    stmt: IrStmt,
    out: &mut Vec<IrStmt>,
    budget: &mut usize,
) -> bool {
    match stmt {
        IrStmt::Call(call) => inline_stmt_call(prog, facts, caller_fi, call, out, budget),
        IrStmt::Local { locals, mut values } if locals.len() == 1 && values.len() == 1 && values[0].is_call() => {
            let IrExpr::Call(call) = values.swap_remove(0) else { unreachable!() };
            let lid = locals[0];
            if let Some(t) = resolve_inline_target(prog, facts, caller_fi, &call) {
                emit_inlined_into(prog, caller_fi, call, &t, Some(lid), out, budget);
                return true;
            }
            out.push(IrStmt::Local { locals, values: vec![IrExpr::Call(call)] });
            false
        }
        IrStmt::Assign { targets, mut values } if targets.len() == 1 && values.len() == 1 && values[0].is_call() => {
            let IrExpr::Call(call) = values.swap_remove(0) else { unreachable!() };
            if let Some(t) = resolve_inline_target(prog, facts, caller_fi, &call) {
                let tmp = alloc_caller_local(prog, caller_fi);
                emit_inlined_into(prog, caller_fi, call, &t, Some(tmp), out, budget);
                out.push(IrStmt::Assign { targets, values: vec![IrExpr::Local(tmp)] });
                return true;
            }
            out.push(IrStmt::Assign { targets, values: vec![IrExpr::Call(call)] });
            false
        }
        IrStmt::Return(mut values) if values.len() == 1 && values[0].is_call() => {
            let IrExpr::Call(call) = values.swap_remove(0) else { unreachable!() };
            if let Some(t) = resolve_inline_target(prog, facts, caller_fi, &call)
                && !t.stats.may_multi_ret
            {
                let tmp = alloc_caller_local(prog, caller_fi);
                emit_inlined_into(prog, caller_fi, call, &t, Some(tmp), out, budget);
                out.push(IrStmt::Return(vec![IrExpr::Local(tmp)]));
                return true;
            }
            out.push(IrStmt::Return(vec![IrExpr::Call(call)]));
            false
        }
        IrStmt::If { mut branches, else_block } if !branches.is_empty() && branches[0].0.is_call() => {
            let IrExpr::Call(call) = std::mem::replace(&mut branches[0].0, IrExpr::Nil) else { unreachable!() };
            if let Some(t) = resolve_inline_target(prog, facts, caller_fi, &call) {
                let tmp = alloc_caller_local(prog, caller_fi);
                emit_inlined_into(prog, caller_fi, call, &t, Some(tmp), out, budget);
                branches[0].0 = IrExpr::Local(tmp);
                out.push(IrStmt::If { branches, else_block });
                return true;
            }
            branches[0].0 = IrExpr::Call(call);
            out.push(IrStmt::If { branches, else_block });
            false
        }
        other => {
            out.push(other);
            false
        }
    }
}

fn inline_stmt_call(
    prog: &mut ProgramHir,
    facts: &ProgramFacts,
    caller_fi: usize,
    mut call: IrCall,
    out: &mut Vec<IrStmt>,
    budget: &mut usize,
) -> bool {
    let changed = hoist_inlineable_call_args(prog, facts, caller_fi, &mut call, out, budget);
    if *budget > 0
        && let Some(t) = resolve_inline_target(prog, facts, caller_fi, &call)
    {
        emit_inlined_into(prog, caller_fi, call, &t, None, out, budget);
        return true;
    }
    out.push(IrStmt::Call(call));
    changed
}

fn hoist_inlineable_call_args(
    prog: &mut ProgramHir,
    facts: &ProgramFacts,
    caller_fi: usize,
    call: &mut IrCall,
    out: &mut Vec<IrStmt>,
    budget: &mut usize,
) -> bool {
    let has_hoistable = call.args.iter().any(|a| {
        matches!(a, IrExpr::Call(ac) if resolve_inline_target(prog, facts, caller_fi, ac).is_some())
    });
    if !has_hoistable {
        return false;
    }
    let mut changed = false;
    if !is_pure_atom(&call.callee) {
        let orig = std::mem::replace(&mut *call.callee, IrExpr::Nil);
        let tmp = alloc_caller_local(prog, caller_fi);
        out.push(IrStmt::Local { locals: vec![tmp], values: vec![orig] });
        *call.callee = IrExpr::Local(tmp);
    }
    for idx in 0..call.args.len() {
        if *budget > 0
            && call.args[idx].is_call()
            && let IrExpr::Call(ac) = std::mem::replace(&mut call.args[idx], IrExpr::Nil)
        {
            if let Some(t) = resolve_inline_target(prog, facts, caller_fi, &ac) {
                let tmp = alloc_caller_local(prog, caller_fi);
                emit_inlined_into(prog, caller_fi, ac, &t, Some(tmp), out, budget);
                call.args[idx] = IrExpr::Local(tmp);
                changed = true;
                continue;
            }
            call.args[idx] = IrExpr::Call(ac);
        }
        let more_after = *budget > 0
            && call.args[idx + 1..]
                .iter()
                .any(|a| matches!(a, IrExpr::Call(ac) if resolve_inline_target(prog, facts, caller_fi, ac).is_some()));
        if more_after && !is_pure_atom(&call.args[idx]) {
            let orig = std::mem::replace(&mut call.args[idx], IrExpr::Nil);
            let tmp = alloc_caller_local(prog, caller_fi);
            out.push(IrStmt::Local { locals: vec![tmp], values: vec![orig] });
            call.args[idx] = IrExpr::Local(tmp);
        }
    }
    changed
}

fn emit_inlined_into(
    prog: &mut ProgramHir,
    caller_fi: usize,
    call: IrCall,
    target: &InlineTarget,
    ret_lid: Option<LocalId>,
    out: &mut Vec<IrStmt>,
    budget: &mut usize,
) {
    let fi = target.fid.0 as usize;
    let always_ret = block_always_returns(&prog.funcs[fi].body);
    if let Some(lid) = ret_lid {
        prog.funcs[caller_fi].local_reassigned[lid.0 as usize] = 1;
        if !always_ret {
            out.push(IrStmt::Local { locals: vec![lid], values: vec![IrExpr::Nil] });
        }
    }
    if !target.guard {
        let stmt = build_inlined_stmt(prog, caller_fi, call, target, ret_lid, budget);
        out.push(stmt);
        return;
    }
    let recv_lid = alloc_caller_local(prog, caller_fi);
    let mut guard_call = call;
    let recv_expr = std::mem::replace(&mut *guard_call.callee, IrExpr::Local(recv_lid));
    out.push(IrStmt::Local { locals: vec![recv_lid], values: vec![recv_expr] });
    let else_call = guard_call.clone();
    let then_stmt = build_inlined_stmt(prog, caller_fi, guard_call, target, ret_lid, budget);
    let else_stmt = match ret_lid {
        Some(rl) => IrStmt::Assign { targets: vec![IrLValue::Local(rl)], values: vec![IrExpr::Call(else_call)] },
        None => IrStmt::Call(else_call),
    };
    let cond = IrExpr::Binary { op: BinOp::Ne, left: Box::new(IrExpr::Local(recv_lid)), right: Box::new(IrExpr::Nil) };
    out.push(IrStmt::If {
        branches: vec![(cond, IrBlock { stmts: vec![then_stmt] })],
        else_block: Some(IrBlock { stmts: vec![else_stmt] }),
    });
}

fn build_inlined_stmt(
    prog: &mut ProgramHir,
    caller_fi: usize,
    call: IrCall,
    target: &InlineTarget,
    ret_lid: Option<LocalId>,
    budget: &mut usize,
) -> IrStmt {
    let fi = target.fid.0 as usize;
    let n_locals = prog.funcs[fi].num_locals;
    let params = prog.funcs[fi].params.clone();
    let callee_body = prog.funcs[fi].body.clone();
    let callee_reassigned = prog.funcs[fi].local_reassigned.clone();
    let callee_captures = prog.funcs[fi].local_captures.clone();
    *budget = budget.saturating_sub(target.stats.stmt_count.max(1));
    let mut eff_args = Vec::with_capacity(call.args.len() + usize::from(call.method.is_some()));
    if call.method.is_some() {
        eff_args.push(*call.callee);
    }
    eff_args.extend(call.args);
    while eff_args.len() < params.len() {
        eff_args.push(IrExpr::Nil);
    }
    let mut local_map = vec![LocalId(0); n_locals];
    let mut param_lids = Vec::with_capacity(params.len());
    let mut bind_vals = Vec::with_capacity(params.len());
    let can_alias_all = eff_args.len() == params.len();
    for (idx, p) in params.iter().enumerate() {
        let pi = p.0 as usize;
        if can_alias_all
            && callee_reassigned[pi] == 0
            && callee_captures[pi] == CaptureKind::None
            && let IrExpr::Local(src) = eff_args[idx]
            && prog.funcs[caller_fi].local_reassigned[src.0 as usize] == 0
            && prog.funcs[caller_fi].local_captures[src.0 as usize] == CaptureKind::None
        {
            local_map[pi] = src;
            continue;
        }
        let fresh = alloc_caller_local(prog, caller_fi);
        local_map[pi] = fresh;
        param_lids.push(fresh);
        bind_vals.push(std::mem::replace(&mut eff_args[idx], IrExpr::Nil));
    }
    for li in 0..n_locals {
        if !params.iter().any(|p| p.0 as usize == li) {
            local_map[li] = alloc_caller_local(prog, caller_fi);
        }
    }
    let mut body_stmts = Vec::with_capacity(1 + callee_body.stmts.len());
    if !param_lids.is_empty() {
        body_stmts.push(IrStmt::Local { locals: param_lids, values: bind_vals });
    }
    let env = RemapEnv { local_map, upval_map: target.umap.clone(), ret_lid };
    if is_only_tail_return(&callee_body) {
        let len = callee_body.stmts.len();
        for s in callee_body.stmts.iter().take(len.saturating_sub(1)) {
            body_stmts.push(remap_stmt(prog, &env, s, false));
        }
        if let Some(last) = callee_body.stmts.last() {
            if let IrStmt::Return(vs) = last {
                push_return_assign_stmts(prog, &env, vs, false, &mut body_stmts);
            } else {
                body_stmts.push(remap_stmt(prog, &env, last, false));
            }
        }
        return IrStmt::Do(IrBlock { stmts: body_stmts });
    }
    for s in &callee_body.stmts {
        body_stmts.push(remap_stmt(prog, &env, s, true));
    }
    IrStmt::Repeat { body: IrBlock { stmts: body_stmts }, cond: IrExpr::Bool(true) }
}

fn inline_exprs_in_stmt(
    prog: &mut ProgramHir,
    facts: &ProgramFacts,
    caller_fi: usize,
    stmt: &mut IrStmt,
    budget: &mut usize,
) -> bool {
    match stmt {
        IrStmt::Assign { targets, values } => {
            let mut ch = false;
            for lv in targets {
                match lv {
                    IrLValue::Field { table, .. } => ch |= inline_in_expr(prog, facts, caller_fi, table, budget),
                    IrLValue::Index { table, key } => {
                        ch |= inline_in_expr(prog, facts, caller_fi, table, budget);
                        ch |= inline_in_expr(prog, facts, caller_fi, key, budget);
                    }
                    _ => {}
                }
            }
            for e in values {
                ch |= inline_in_expr(prog, facts, caller_fi, e, budget);
            }
            ch
        }
        IrStmt::Local { values, .. } | IrStmt::Return(values) => {
            values.iter_mut().fold(false, |acc, e| acc | inline_in_expr(prog, facts, caller_fi, e, budget))
        }
        IrStmt::Call(c) => {
            let mut ch = inline_in_expr(prog, facts, caller_fi, &mut c.callee, budget);
            for a in &mut c.args {
                ch |= inline_in_expr(prog, facts, caller_fi, a, budget);
            }
            ch
        }
        IrStmt::If { branches, .. } => {
            branches.iter_mut().fold(false, |acc, (c, _)| acc | inline_in_expr(prog, facts, caller_fi, c, budget))
        }
        IrStmt::While { cond, .. } | IrStmt::Repeat { cond, .. } => inline_in_expr(prog, facts, caller_fi, cond, budget),
        IrStmt::ForNum { start, stop, step, .. } => {
            [start, stop].into_iter().chain(step).fold(false, |acc, e| acc | inline_in_expr(prog, facts, caller_fi, e, budget))
        }
        IrStmt::ForIn { iters, .. } => {
            iters.iter_mut().fold(false, |acc, e| acc | inline_in_expr(prog, facts, caller_fi, e, budget))
        }
        IrStmt::Do(_) | IrStmt::Break => false,
    }
}

fn inline_in_expr(
    prog: &mut ProgramHir,
    facts: &ProgramFacts,
    caller_fi: usize,
    expr: &mut IrExpr,
    budget: &mut usize,
) -> bool {
    let mut ch = false;
    match expr {
        IrExpr::Unary { expr: inner, .. } | IrExpr::Field { table: inner, .. } => {
            ch |= inline_in_expr(prog, facts, caller_fi, inner, budget);
        }
        IrExpr::Binary { left, right, .. } | IrExpr::Index { table: left, key: right } => {
            ch |= inline_in_expr(prog, facts, caller_fi, left, budget);
            ch |= inline_in_expr(prog, facts, caller_fi, right, budget);
        }
        IrExpr::Call(call) => {
            ch |= inline_in_expr(prog, facts, caller_fi, &mut call.callee, budget);
            for a in &mut call.args {
                ch |= inline_in_expr(prog, facts, caller_fi, a, budget);
            }
            if *budget > 0
                && let Some(repl) = try_inline_expr_call(prog, facts, caller_fi, call, budget)
            {
                *expr = repl;
                return true;
            }
        }
        IrExpr::Table { fields, .. } => {
            for f in fields {
                match f {
                    IrTableField::Positional(a) | IrTableField::Named(_, a) => ch |= inline_in_expr(prog, facts, caller_fi, a, budget),
                    IrTableField::Indexed(k, v) => {
                        ch |= inline_in_expr(prog, facts, caller_fi, k, budget);
                        ch |= inline_in_expr(prog, facts, caller_fi, v, budget);
                    }
                }
            }
        }
        _ => {}
    }
    ch
}

fn try_inline_expr_call(
    prog: &mut ProgramHir,
    facts: &ProgramFacts,
    caller_fi: usize,
    call: &IrCall,
    budget: &mut usize,
) -> Option<IrExpr> {
    let target = resolve_inline_target(prog, facts, caller_fi, call)?;
    if target.guard {
        return None;
    }
    let callee = &prog.funcs[target.fid.0 as usize];
    if callee.num_locals != callee.params.len() {
        return None;
    }
    let [IrStmt::Return(vs)] = callee.body.stmts.as_slice() else {
        return None;
    };
    if vs.len() != 1 {
        return None;
    }
    let ret_expr = &vs[0];
    let mut eff_args = Vec::with_capacity(call.args.len() + usize::from(call.method.is_some()));
    if call.method.is_some() {
        eff_args.push((*call.callee).clone());
    }
    eff_args.extend(call.args.iter().cloned());
    if !eff_args.iter().all(is_pure_atom) && !is_strict_ltr_single_use(ret_expr, &callee.params, &eff_args) {
        return None;
    }
    *budget = budget.saturating_sub(1);
    let ret_clone = ret_expr.clone();
    let params = callee.params.clone();
    let subst = ExprSubst { params: &params, eff_args: &eff_args, upval_map: &target.umap };
    Some(subst_expr(prog, &subst, &ret_clone))
}
