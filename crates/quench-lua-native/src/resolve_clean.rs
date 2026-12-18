//! HIR post-folding structural cleanups: Do-flattening, single-assign collapsing, upval compaction, and dead export pruning.

use crate::hir::*;

pub(crate) fn post_fold_cleanup(prog: &mut ProgramHir) {
    flatten_do_blocks(prog);
    collapse_single_assigns(prog);
    crate::resolve_fold::run_fold_loop(prog);
    strip_dead_upvals_and_recompute(prog);
    prune_dead_module_exports(prog);
    strip_dead_upvals_and_recompute(prog);
}

pub(crate) fn flatten_do_blocks(prog: &mut ProgramHir) {
    for f in &mut prog.funcs {
        flatten_block(&mut f.body);
    }
}

fn flatten_block(block: &mut IrBlock) {
    let orig = std::mem::take(&mut block.stmts);
    let mut out = Vec::with_capacity(orig.len());
    for mut s in orig {
        match &mut s {
            IrStmt::Do(inner) => {
                flatten_block(inner);
                out.append(&mut inner.stmts);
            }
            IrStmt::If { branches, else_block } => {
                branches.iter_mut().for_each(|(_, b)| flatten_block(b));
                if let Some(eb) = else_block {
                    flatten_block(eb);
                }
                out.push(s);
            }
            IrStmt::While { body, .. }
            | IrStmt::Repeat { body, .. }
            | IrStmt::ForNum { body, .. }
            | IrStmt::ForIn { body, .. } => {
                flatten_block(body);
                out.push(s);
            }
            _ => out.push(s),
        }
    }
    block.stmts = out;
}

pub(crate) fn resolve_upval_root(prog: &ProgramHir, mut fidx: usize, mut uid: UpvalId) -> Option<(usize, usize)> {
    loop {
        let cap = prog.funcs[fidx].upvals.get(uid.0 as usize)?;
        let parent = prog.funcs[fidx].parent?;
        if !cap.from_parent_upval {
            return Some((parent, cap.source_index as usize));
        }
        fidx = parent;
        uid = UpvalId(cap.source_index);
    }
}

fn collapse_single_assigns(prog: &mut ProgramHir) {
    for fidx in 0..prog.funcs.len() {
        let mut counts = vec![0_usize; prog.funcs[fidx].num_locals];
        count_assigns_prog(prog, fidx, &mut counts);
        try_collapse_func(prog, fidx, &counts);
    }
}

fn count_assigns_prog(prog: &ProgramHir, target_fidx: usize, counts: &mut [usize]) {
    for fi in 0..prog.funcs.len() {
        count_assigns_block(prog, fi, target_fidx, &prog.funcs[fi].body, counts);
    }
}

fn count_assigns_block(prog: &ProgramHir, cur_fi: usize, target_fi: usize, b: &IrBlock, counts: &mut [usize]) {
    for s in &b.stmts {
        match s {
            IrStmt::Do(inner)
            | IrStmt::While { body: inner, .. }
            | IrStmt::Repeat { body: inner, .. }
            | IrStmt::ForNum { body: inner, .. }
            | IrStmt::ForIn { body: inner, .. } => count_assigns_block(prog, cur_fi, target_fi, inner, counts),
            IrStmt::If { branches, else_block } => {
                branches.iter().for_each(|(_, ib)| count_assigns_block(prog, cur_fi, target_fi, ib, counts));
                if let Some(eb) = else_block {
                    count_assigns_block(prog, cur_fi, target_fi, eb, counts);
                }
            }
            IrStmt::Assign { targets, .. } => {
                for lv in targets {
                    match lv {
                        IrLValue::Local(lid) if cur_fi == target_fi => counts[lid.0 as usize] += 1,
                        IrLValue::Upval(u, _) => {
                            if let Some((rf, rl)) = resolve_upval_root(prog, cur_fi, *u)
                                && rf == target_fi
                            {
                                counts[rl] += 1;
                            }
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
}

fn try_collapse_func(prog: &mut ProgramHir, fidx: usize, counts: &[usize]) {
    let num_locals = prog.funcs[fidx].num_locals;
    for lid_idx in 0..num_locals {
        if counts[lid_idx] != 1 {
            continue;
        }
        let lid = LocalId(lid_idx as u32);
        let stmts = &prog.funcs[fidx].body.stmts;
        let Some(decl_idx) = find_uninit_local_decl(stmts, lid) else {
            continue;
        };
        let Some(asg_idx) = ((decl_idx + 1)..stmts.len()).find(|&i| is_single_local_assign(&stmts[i], lid)) else {
            continue;
        };
        if !can_collapse_assign(prog, fidx, lid, decl_idx, asg_idx) {
            continue;
        }
        let IrStmt::Assign { mut values, .. } =
            std::mem::replace(&mut prog.funcs[fidx].body.stmts[asg_idx], IrStmt::Do(IrBlock { stmts: Vec::new() }))
        else {
            unreachable!();
        };
        let rhs = values.swap_remove(0);
        set_local_init_rhs(&mut prog.funcs[fidx].body.stmts[decl_idx], lid, rhs);
        prog.funcs[fidx].local_reassigned[lid_idx] = 0;
    }
    flatten_block(&mut prog.funcs[fidx].body);
}

fn find_uninit_local_decl(stmts: &[IrStmt], lid: LocalId) -> Option<usize> {
    stmts.iter().position(|s| {
        let IrStmt::Local { locals, values } = s else {
            return false;
        };
        let trailing_call = !values.is_empty() && locals.len() > values.len() && values.last().is_some_and(IrExpr::is_call);
        if trailing_call {
            return false;
        }
        locals.iter().enumerate().any(|(pos, l)| *l == lid && matches!(values.get(pos), None | Some(IrExpr::Nil)))
    })
}

fn set_local_init_rhs(stmt: &mut IrStmt, lid: LocalId, rhs: IrExpr) {
    let IrStmt::Local { locals, values } = stmt else {
        return;
    };
    let Some(pos) = locals.iter().position(|l| *l == lid) else {
        return;
    };
    while values.len() <= pos {
        values.push(IrExpr::Nil);
    }
    values[pos] = rhs;
}

fn closure_captures_local(prog: &ProgramHir, target_fi: usize, cfid: FuncId, lid: LocalId) -> bool {
    let cf = &prog.funcs[cfid.0 as usize];
    (0..cf.upvals.len())
        .any(|u| resolve_upval_root(prog, cfid.0 as usize, UpvalId(u as u32)) == Some((target_fi, lid.0 as usize)))
}

fn stmt_uses_local(prog: &ProgramHir, target_fi: usize, s: &IrStmt, lid: LocalId) -> bool {
    match s {
        IrStmt::Do(b) => b.stmts.iter().any(|x| stmt_uses_local(prog, target_fi, x, lid)),
        IrStmt::Local { values, .. } | IrStmt::Return(values) => {
            values.iter().any(|e| expr_uses_local(prog, target_fi, e, lid))
        }
        IrStmt::Assign { targets, values } => {
            targets.iter().any(|lv| lvalue_uses_local(prog, target_fi, lv, lid))
                || values.iter().any(|e| expr_uses_local(prog, target_fi, e, lid))
        }
        IrStmt::Call(c) => {
            expr_uses_local(prog, target_fi, &c.callee, lid)
                || c.args.iter().any(|e| expr_uses_local(prog, target_fi, e, lid))
        }
        _ => stmt_ctrl_uses_local(prog, target_fi, s, lid),
    }
}

fn lvalue_uses_local(prog: &ProgramHir, target_fi: usize, lv: &IrLValue, lid: LocalId) -> bool {
    match lv {
        IrLValue::Local(t) => *t == lid,
        IrLValue::Field { table, .. } => expr_uses_local(prog, target_fi, table, lid),
        IrLValue::Index { table, key } => {
            expr_uses_local(prog, target_fi, table, lid) || expr_uses_local(prog, target_fi, key, lid)
        }
        _ => false,
    }
}

fn stmt_ctrl_uses_local(prog: &ProgramHir, target_fi: usize, s: &IrStmt, lid: LocalId) -> bool {
    match s {
        IrStmt::If { branches, else_block } => {
            branches.iter().any(|(c, b)| {
                expr_uses_local(prog, target_fi, c, lid)
                    || b.stmts.iter().any(|x| stmt_uses_local(prog, target_fi, x, lid))
            }) || else_block
                .as_ref()
                .is_some_and(|eb| eb.stmts.iter().any(|x| stmt_uses_local(prog, target_fi, x, lid)))
        }
        IrStmt::While { cond, body } | IrStmt::Repeat { body, cond } => {
            expr_uses_local(prog, target_fi, cond, lid)
                || body.stmts.iter().any(|x| stmt_uses_local(prog, target_fi, x, lid))
        }
        IrStmt::ForNum { start, stop, step, body, .. } => {
            [start, stop].into_iter().chain(step.as_ref()).any(|e| expr_uses_local(prog, target_fi, e, lid))
                || body.stmts.iter().any(|x| stmt_uses_local(prog, target_fi, x, lid))
        }
        IrStmt::ForIn { iters, body, .. } => {
            iters.iter().any(|e| expr_uses_local(prog, target_fi, e, lid))
                || body.stmts.iter().any(|x| stmt_uses_local(prog, target_fi, x, lid))
        }
        _ => false,
    }
}

fn expr_uses_local(prog: &ProgramHir, target_fi: usize, e: &IrExpr, lid: LocalId) -> bool {
    match e {
        IrExpr::Local(l) => *l == lid,
        IrExpr::Closure(cfid) => closure_captures_local(prog, target_fi, *cfid, lid),
        IrExpr::Unary { expr: inner, .. } | IrExpr::Field { table: inner, .. } => {
            expr_uses_local(prog, target_fi, inner, lid)
        }
        IrExpr::Binary { left, right, .. } | IrExpr::Index { table: left, key: right } => {
            expr_uses_local(prog, target_fi, left, lid) || expr_uses_local(prog, target_fi, right, lid)
        }
        IrExpr::Call(c) => {
            expr_uses_local(prog, target_fi, &c.callee, lid)
                || c.args.iter().any(|a| expr_uses_local(prog, target_fi, a, lid))
        }
        IrExpr::Table { fields, .. } => fields.iter().any(|f| match f {
            IrTableField::Positional(a) | IrTableField::Named(_, a) => expr_uses_local(prog, target_fi, a, lid),
            IrTableField::Indexed(k, v) => {
                expr_uses_local(prog, target_fi, k, lid) || expr_uses_local(prog, target_fi, v, lid)
            }
        }),
        _ => false,
    }
}

fn is_empty_do(s: &IrStmt) -> bool {
    matches!(s, IrStmt::Do(b) if b.stmts.is_empty())
}

fn is_pure_closed_expr(prog: &ProgramHir, e: &IrExpr) -> bool {
    match e {
        IrExpr::Nil
        | IrExpr::Bool(_)
        | IrExpr::Int(_)
        | IrExpr::Float(_)
        | IrExpr::Str(_)
        | IrExpr::BuiltinFn(_)
        | IrExpr::BuiltinLib(_) => true,
        IrExpr::Closure(fid) => prog.funcs[fid.0 as usize].upvals.is_empty(),
        _ => false,
    }
}

fn intervening_safe_for_rhs(prog: &ProgramHir, fidx: usize, stmts: &[IrStmt], rhs: &IrExpr) -> bool {
    if stmts.iter().all(is_empty_do) || is_pure_closed_expr(prog, rhs) {
        return true;
    }
    stmts.iter().all(|s| {
        is_empty_do(s)
            || matches!(
                s,
                IrStmt::Local { locals, values }
                    if values.iter().all(|v| is_pure_closed_expr(prog, v))
                        && !locals.iter().any(|l| expr_uses_local(prog, fidx, rhs, *l))
            )
    })
}

fn can_collapse_assign(prog: &ProgramHir, fidx: usize, lid: LocalId, decl_idx: usize, asg_idx: usize) -> bool {
    let stmts = &prog.funcs[fidx].body.stmts;
    let IrStmt::Local { locals, values } = &stmts[decl_idx] else {
        return false;
    };
    let Some(pos) = locals.iter().position(|l| *l == lid) else {
        return false;
    };
    if !values.iter().skip(pos + 1).all(|e| is_pure_closed_expr(prog, e)) {
        return false;
    }
    let IrStmt::Assign { values: asg_vals, .. } = &stmts[asg_idx] else {
        return false;
    };
    let rhs = &asg_vals[0];
    !((decl_idx + 1)..asg_idx).any(|i| stmt_uses_local(prog, fidx, &stmts[i], lid))
        && !expr_uses_local(prog, fidx, rhs, lid)
        && intervening_safe_for_rhs(prog, fidx, &stmts[(decl_idx + 1)..asg_idx], rhs)
}

fn is_single_local_assign(s: &IrStmt, lid: LocalId) -> bool {
    matches!(
        s,
        IrStmt::Assign { targets, values }
            if matches!(targets.as_slice(), [IrLValue::Local(t)] if *t == lid) && values.len() == 1
    )
}

pub(crate) fn strip_dead_upvals_and_recompute(prog: &mut ProgramHir) {
    let mut reachable = vec![false; prog.funcs.len()];
    mark_reachable_funcs(prog, &mut reachable);
    for fidx in (1..prog.funcs.len()).rev() {
        if !reachable[fidx] || prog.funcs[fidx].upvals.is_empty() {
            continue;
        }
        compact_func_upvals(prog, fidx);
    }
    for fidx in 0..prog.funcs.len() {
        prog.funcs[fidx].local_reassigned.fill(0);
        let mut counts = vec![0_usize; prog.funcs[fidx].num_locals];
        count_assigns_prog(prog, fidx, &mut counts);
        for (li, c) in counts.into_iter().enumerate() {
            if c > 0 {
                prog.funcs[fidx].local_reassigned[li] = 1;
            }
        }
    }
    recompute_capture_boxing(prog, &reachable);
}

fn mark_reachable_funcs(prog: &ProgramHir, reachable: &mut [bool]) {
    if prog.funcs.is_empty() {
        return;
    }
    let mut work = vec![0_usize];
    reachable[0] = true;
    while let Some(fidx) = work.pop() {
        scan_block_closures(&prog.funcs[fidx].body, reachable, &mut work);
    }
}

fn scan_block_closures(b: &IrBlock, reachable: &mut [bool], work: &mut Vec<usize>) {
    for s in &b.stmts {
        match s {
            IrStmt::Do(ib)
            | IrStmt::While { body: ib, .. }
            | IrStmt::Repeat { body: ib, .. }
            | IrStmt::ForNum { body: ib, .. }
            | IrStmt::ForIn { body: ib, .. } => {
                if let IrStmt::While { cond, .. } | IrStmt::Repeat { cond, .. } = s {
                    scan_expr_closures(cond, reachable, work);
                } else if let IrStmt::ForNum { start, stop, step, .. } = s {
                    scan_expr_closures(start, reachable, work);
                    scan_expr_closures(stop, reachable, work);
                    if let Some(st) = step {
                        scan_expr_closures(st, reachable, work);
                    }
                } else if let IrStmt::ForIn { iters, .. } = s {
                    iters.iter().for_each(|e| scan_expr_closures(e, reachable, work));
                }
                scan_block_closures(ib, reachable, work);
            }
            IrStmt::Local { values, .. } | IrStmt::Return(values) => {
                values.iter().for_each(|e| scan_expr_closures(e, reachable, work));
            }
            IrStmt::Assign { targets, values } => {
                for lv in targets {
                    if let IrLValue::Field { table, .. } | IrLValue::Index { table, .. } = lv {
                        scan_expr_closures(table, reachable, work);
                    }
                    if let IrLValue::Index { key, .. } = lv {
                        scan_expr_closures(key, reachable, work);
                    }
                }
                values.iter().for_each(|e| scan_expr_closures(e, reachable, work));
            }
            IrStmt::Call(c) => {
                scan_expr_closures(&c.callee, reachable, work);
                c.args.iter().for_each(|e| scan_expr_closures(e, reachable, work));
            }
            IrStmt::If { branches, else_block } => {
                for (c, ib) in branches {
                    scan_expr_closures(c, reachable, work);
                    scan_block_closures(ib, reachable, work);
                }
                if let Some(eb) = else_block {
                    scan_block_closures(eb, reachable, work);
                }
            }
            IrStmt::Break => {}
        }
    }
}

fn scan_expr_closures(e: &IrExpr, reachable: &mut [bool], work: &mut Vec<usize>) {
    match e {
        IrExpr::Closure(fid) => {
            let idx = fid.0 as usize;
            if !reachable[idx] {
                reachable[idx] = true;
                work.push(idx);
            }
        }
        IrExpr::Unary { expr: inner, .. } | IrExpr::Field { table: inner, .. } => {
            scan_expr_closures(inner, reachable, work);
        }
        IrExpr::Binary { left, right, .. } | IrExpr::Index { table: left, key: right } => {
            scan_expr_closures(left, reachable, work);
            scan_expr_closures(right, reachable, work);
        }
        IrExpr::Call(c) => {
            scan_expr_closures(&c.callee, reachable, work);
            c.args.iter().for_each(|a| scan_expr_closures(a, reachable, work));
        }
        IrExpr::Table { fields, .. } => {
            for f in fields {
                match f {
                    IrTableField::Positional(a) | IrTableField::Named(_, a) => {
                        scan_expr_closures(a, reachable, work);
                    }
                    IrTableField::Indexed(k, v) => {
                        scan_expr_closures(k, reachable, work);
                        scan_expr_closures(v, reachable, work);
                    }
                }
            }
        }
        _ => {}
    }
}

fn compact_func_upvals(prog: &mut ProgramHir, fidx: usize) {
    let nuv = prog.funcs[fidx].upvals.len();
    let mut used = vec![false; nuv];
    collect_upval_uses_block(&prog.funcs[fidx].body, &mut used);
    for child in &prog.funcs {
        if child.parent == Some(fidx) {
            for cap in &child.upvals {
                if cap.from_parent_upval {
                    used[cap.source_index as usize] = true;
                }
            }
        }
    }
    if used.iter().all(|&u| u) {
        return;
    }
    let mut map = vec![0_u32; nuv];
    let mut next = 0_u32;
    let orig = std::mem::take(&mut prog.funcs[fidx].upvals);
    for (i, cap) in orig.into_iter().enumerate() {
        if used[i] {
            map[i] = next;
            next += 1;
            prog.funcs[fidx].upvals.push(cap);
        }
    }
    remap_upvals_block(&mut prog.funcs[fidx].body, &map);
    for child in &mut prog.funcs {
        if child.parent == Some(fidx) {
            for cap in &mut child.upvals {
                if cap.from_parent_upval {
                    cap.source_index = map[cap.source_index as usize];
                }
            }
        }
    }
}

fn collect_upval_uses_block(b: &IrBlock, used: &mut [bool]) {
    for s in &b.stmts {
        match s {
            IrStmt::Do(ib)
            | IrStmt::While { body: ib, .. }
            | IrStmt::Repeat { body: ib, .. }
            | IrStmt::ForNum { body: ib, .. }
            | IrStmt::ForIn { body: ib, .. } => {
                if let IrStmt::While { cond, .. } | IrStmt::Repeat { cond, .. } = s {
                    collect_upval_uses_expr(cond, used);
                } else if let IrStmt::ForNum { start, stop, step, .. } = s {
                    collect_upval_uses_expr(start, used);
                    collect_upval_uses_expr(stop, used);
                    if let Some(st) = step {
                        collect_upval_uses_expr(st, used);
                    }
                } else if let IrStmt::ForIn { iters, .. } = s {
                    iters.iter().for_each(|e| collect_upval_uses_expr(e, used));
                }
                collect_upval_uses_block(ib, used);
            }
            IrStmt::Local { values, .. } | IrStmt::Return(values) => {
                values.iter().for_each(|e| collect_upval_uses_expr(e, used));
            }
            IrStmt::Assign { targets, values } => {
                for lv in targets {
                    match lv {
                        IrLValue::Upval(u, _) => used[u.0 as usize] = true,
                        IrLValue::Field { table, .. } => collect_upval_uses_expr(table, used),
                        IrLValue::Index { table, key } => {
                            collect_upval_uses_expr(table, used);
                            collect_upval_uses_expr(key, used);
                        }
                        _ => {}
                    }
                }
                values.iter().for_each(|e| collect_upval_uses_expr(e, used));
            }
            IrStmt::Call(c) => {
                collect_upval_uses_expr(&c.callee, used);
                c.args.iter().for_each(|e| collect_upval_uses_expr(e, used));
            }
            IrStmt::If { branches, else_block } => {
                branches.iter().for_each(|(c, ib)| {
                    collect_upval_uses_expr(c, used);
                    collect_upval_uses_block(ib, used);
                });
                if let Some(eb) = else_block {
                    collect_upval_uses_block(eb, used);
                }
            }
            IrStmt::Break => {}
        }
    }
}

fn collect_upval_uses_expr(e: &IrExpr, used: &mut [bool]) {
    match e {
        IrExpr::Upval(u, _) => used[u.0 as usize] = true,
        IrExpr::Unary { expr: inner, .. } | IrExpr::Field { table: inner, .. } => {
            collect_upval_uses_expr(inner, used);
        }
        IrExpr::Binary { left, right, .. } | IrExpr::Index { table: left, key: right } => {
            collect_upval_uses_expr(left, used);
            collect_upval_uses_expr(right, used);
        }
        IrExpr::Call(c) => {
            collect_upval_uses_expr(&c.callee, used);
            c.args.iter().for_each(|a| collect_upval_uses_expr(a, used));
        }
        IrExpr::Table { fields, .. } => {
            for f in fields {
                match f {
                    IrTableField::Positional(a) | IrTableField::Named(_, a) => {
                        collect_upval_uses_expr(a, used);
                    }
                    IrTableField::Indexed(k, v) => {
                        collect_upval_uses_expr(k, used);
                        collect_upval_uses_expr(v, used);
                    }
                }
            }
        }
        _ => {}
    }
}

fn remap_upvals_block(b: &mut IrBlock, map: &[u32]) {
    for s in &mut b.stmts {
        match s {
            IrStmt::Do(ib) => remap_upvals_block(ib, map),
            IrStmt::While { cond, body: ib } | IrStmt::Repeat { body: ib, cond } => {
                remap_upvals_expr(cond, map);
                remap_upvals_block(ib, map);
            }
            IrStmt::ForNum { start, stop, step, body: ib, .. } => {
                remap_upvals_expr(start, map);
                remap_upvals_expr(stop, map);
                if let Some(st) = step {
                    remap_upvals_expr(st, map);
                }
                remap_upvals_block(ib, map);
            }
            IrStmt::ForIn { iters, body: ib, .. } => {
                iters.iter_mut().for_each(|e| remap_upvals_expr(e, map));
                remap_upvals_block(ib, map);
            }
            IrStmt::Local { values, .. } | IrStmt::Return(values) => {
                values.iter_mut().for_each(|e| remap_upvals_expr(e, map));
            }
            IrStmt::Assign { targets, values } => {
                for lv in targets {
                    match lv {
                        IrLValue::Upval(u, _) => *u = UpvalId(map[u.0 as usize]),
                        IrLValue::Field { table, .. } => remap_upvals_expr(table, map),
                        IrLValue::Index { table, key } => {
                            remap_upvals_expr(table, map);
                            remap_upvals_expr(key, map);
                        }
                        _ => {}
                    }
                }
                values.iter_mut().for_each(|e| remap_upvals_expr(e, map));
            }
            IrStmt::Call(c) => {
                remap_upvals_expr(&mut c.callee, map);
                c.args.iter_mut().for_each(|e| remap_upvals_expr(e, map));
            }
            IrStmt::If { branches, else_block } => {
                branches.iter_mut().for_each(|(c, ib)| {
                    remap_upvals_expr(c, map);
                    remap_upvals_block(ib, map);
                });
                if let Some(eb) = else_block {
                    remap_upvals_block(eb, map);
                }
            }
            IrStmt::Break => {}
        }
    }
}

fn remap_upvals_expr(e: &mut IrExpr, map: &[u32]) {
    match e {
        IrExpr::Upval(u, _) => *u = UpvalId(map[u.0 as usize]),
        IrExpr::Unary { expr: inner, .. } | IrExpr::Field { table: inner, .. } => {
            remap_upvals_expr(inner, map);
        }
        IrExpr::Binary { left, right, .. } | IrExpr::Index { table: left, key: right } => {
            remap_upvals_expr(left, map);
            remap_upvals_expr(right, map);
        }
        IrExpr::Call(c) => {
            remap_upvals_expr(&mut c.callee, map);
            c.args.iter_mut().for_each(|a| remap_upvals_expr(a, map));
        }
        IrExpr::Table { fields, .. } => {
            for f in fields {
                match f {
                    IrTableField::Positional(a) | IrTableField::Named(_, a) => remap_upvals_expr(a, map),
                    IrTableField::Indexed(k, v) => {
                        remap_upvals_expr(k, map);
                        remap_upvals_expr(v, map);
                    }
                }
            }
        }
        _ => {}
    }
}

fn recompute_capture_boxing(prog: &mut ProgramHir, reachable: &[bool]) {
    let nfn = prog.funcs.len();
    let mut captured: Vec<Vec<bool>> = prog.funcs.iter().map(|f| vec![false; f.num_locals]).collect();
    for fi in 1..nfn {
        if !reachable[fi] {
            continue;
        }
        for cap in &prog.funcs[fi].upvals {
            if !cap.from_parent_upval
                && let Some(p) = prog.funcs[fi].parent
            {
                captured[p][cap.source_index as usize] = true;
            }
        }
    }
    for (fi, caps) in captured.iter().enumerate().take(nfn) {
        let f = &mut prog.funcs[fi];
        for (li, &is_cap) in caps.iter().enumerate().take(f.num_locals) {
            f.local_captures[li] = if is_cap && f.local_reassigned[li] != 0 {
                CaptureKind::MutableBox
            } else if is_cap {
                CaptureKind::Immutable
            } else {
                CaptureKind::None
            };
        }
    }
    let mut upval_boxes = vec![Vec::new(); nfn];
    for fi in 0..nfn {
        let Some(p) = prog.funcs[fi].parent else {
            continue;
        };
        let parent_caps = prog.funcs[p].local_captures.clone();
        let parent_boxes = upval_boxes[p].clone();
        let f = &mut prog.funcs[fi];
        let mut boxes = Vec::with_capacity(f.upvals.len());
        for cap in &mut f.upvals {
            let is_box = if !cap.from_parent_upval {
                parent_caps[cap.source_index as usize] == CaptureKind::MutableBox
            } else {
                parent_boxes[cap.source_index as usize]
            };
            cap.is_box = is_box;
            boxes.push(is_box);
        }
        set_box_upvals_block(&mut f.body, &boxes);
        upval_boxes[fi] = boxes;
    }
}

fn set_box_upvals_block(b: &mut IrBlock, boxes: &[bool]) {
    for s in &mut b.stmts {
        match s {
            IrStmt::Do(ib) => set_box_upvals_block(ib, boxes),
            IrStmt::While { cond, body: ib } | IrStmt::Repeat { body: ib, cond } => {
                set_box_upvals_expr(cond, boxes);
                set_box_upvals_block(ib, boxes);
            }
            IrStmt::ForNum { start, stop, step, body: ib, .. } => {
                set_box_upvals_expr(start, boxes);
                set_box_upvals_expr(stop, boxes);
                if let Some(st) = step {
                    set_box_upvals_expr(st, boxes);
                }
                set_box_upvals_block(ib, boxes);
            }
            IrStmt::ForIn { iters, body: ib, .. } => {
                iters.iter_mut().for_each(|e| set_box_upvals_expr(e, boxes));
                set_box_upvals_block(ib, boxes);
            }
            IrStmt::Local { values, .. } | IrStmt::Return(values) => {
                values.iter_mut().for_each(|e| set_box_upvals_expr(e, boxes));
            }
            IrStmt::Assign { targets, values } => {
                for lv in targets {
                    match lv {
                        IrLValue::Upval(u, flag) => *flag = boxes[u.0 as usize],
                        IrLValue::Field { table, .. } => set_box_upvals_expr(table, boxes),
                        IrLValue::Index { table, key } => {
                            set_box_upvals_expr(table, boxes);
                            set_box_upvals_expr(key, boxes);
                        }
                        _ => {}
                    }
                }
                values.iter_mut().for_each(|e| set_box_upvals_expr(e, boxes));
            }
            IrStmt::Call(c) => {
                set_box_upvals_expr(&mut c.callee, boxes);
                c.args.iter_mut().for_each(|e| set_box_upvals_expr(e, boxes));
            }
            IrStmt::If { branches, else_block } => {
                branches.iter_mut().for_each(|(c, ib)| {
                    set_box_upvals_expr(c, boxes);
                    set_box_upvals_block(ib, boxes);
                });
                if let Some(eb) = else_block {
                    set_box_upvals_block(eb, boxes);
                }
            }
            IrStmt::Break => {}
        }
    }
}

fn set_box_upvals_expr(e: &mut IrExpr, boxes: &[bool]) {
    match e {
        IrExpr::Upval(u, flag) => *flag = boxes[u.0 as usize],
        IrExpr::Unary { expr: inner, .. } | IrExpr::Field { table: inner, .. } => {
            set_box_upvals_expr(inner, boxes);
        }
        IrExpr::Binary { left, right, .. } | IrExpr::Index { table: left, key: right } => {
            set_box_upvals_expr(left, boxes);
            set_box_upvals_expr(right, boxes);
        }
        IrExpr::Call(c) => {
            set_box_upvals_expr(&mut c.callee, boxes);
            c.args.iter_mut().for_each(|a| set_box_upvals_expr(a, boxes));
        }
        IrExpr::Table { fields, .. } => {
            for f in fields {
                match f {
                    IrTableField::Positional(a) | IrTableField::Named(_, a) => set_box_upvals_expr(a, boxes),
                    IrTableField::Indexed(k, v) => {
                        set_box_upvals_expr(k, boxes);
                        set_box_upvals_expr(v, boxes);
                    }
                }
            }
        }
        _ => {}
    }
}

fn prune_dead_module_exports(prog: &mut ProgramHir) {
    let mut read_keys = vec![false; prog.strings.len()];
    for f in &prog.funcs {
        collect_field_reads(&f.body, &mut read_keys);
    }
    let mut helpers = Vec::new();
    for (hi, hf) in prog.funcs.iter().enumerate() {
        if let Some(loader_fid) = match_module_helper(hf) {
            helpers.push((hi, loader_fid.0 as usize));
        }
    }
    for (hi, loader_idx) in helpers {
        if helper_only_field_accessed(prog, FuncId(hi as u32)) {
            prune_loader_exports(prog, loader_idx, &read_keys);
        }
    }
}

fn match_module_helper(hf: &FuncHir) -> Option<FuncId> {
    if hf.parent.is_some() || !hf.params.is_empty() || !hf.upvals.is_empty() || hf.body.stmts.len() != 2 {
        return None;
    }
    let IrStmt::If { branches, else_block: None } = &hf.body.stmts[0] else {
        return None;
    };
    if branches.len() != 1 || branches[0].1.stmts.len() != 1 {
        return None;
    }
    let IrStmt::Assign { values, .. } = &branches[0].1.stmts[0] else {
        return None;
    };
    if let [IrExpr::Call(IrCall { callee, method: None, args, .. })] = values.as_slice()
        && args.is_empty()
        && let IrExpr::Closure(fid) = &**callee
    {
        return Some(*fid);
    }
    None
}

fn collect_field_reads(b: &IrBlock, read_keys: &mut [bool]) {
    for s in &b.stmts {
        match s {
            IrStmt::Do(ib)
            | IrStmt::While { body: ib, .. }
            | IrStmt::Repeat { body: ib, .. }
            | IrStmt::ForNum { body: ib, .. }
            | IrStmt::ForIn { body: ib, .. } => {
                if let IrStmt::While { cond, .. } | IrStmt::Repeat { cond, .. } = s {
                    collect_field_reads_expr(cond, read_keys);
                } else if let IrStmt::ForNum { start, stop, step, .. } = s {
                    collect_field_reads_expr(start, read_keys);
                    collect_field_reads_expr(stop, read_keys);
                    if let Some(st) = step {
                        collect_field_reads_expr(st, read_keys);
                    }
                } else if let IrStmt::ForIn { iters, .. } = s {
                    iters.iter().for_each(|e| collect_field_reads_expr(e, read_keys));
                }
                collect_field_reads(ib, read_keys);
            }
            IrStmt::Local { values, .. } | IrStmt::Return(values) => {
                values.iter().for_each(|e| collect_field_reads_expr(e, read_keys));
            }
            IrStmt::Assign { targets, values } => {
                for lv in targets {
                    if let IrLValue::Field { table, .. } = lv {
                        collect_field_reads_expr(table, read_keys);
                    } else if let IrLValue::Index { table, key } = lv {
                        collect_field_reads_expr(table, read_keys);
                        collect_field_reads_expr(key, read_keys);
                    }
                }
                values.iter().for_each(|e| collect_field_reads_expr(e, read_keys));
            }
            IrStmt::Call(c) => {
                if let Some(m) = c.method {
                    read_keys[m.0 as usize] = true;
                }
                collect_field_reads_expr(&c.callee, read_keys);
                c.args.iter().for_each(|e| collect_field_reads_expr(e, read_keys));
            }
            IrStmt::If { branches, else_block } => {
                branches.iter().for_each(|(c, ib)| {
                    collect_field_reads_expr(c, read_keys);
                    collect_field_reads(ib, read_keys);
                });
                if let Some(eb) = else_block {
                    collect_field_reads(eb, read_keys);
                }
            }
            IrStmt::Break => {}
        }
    }
}

fn collect_field_reads_expr(e: &IrExpr, read_keys: &mut [bool]) {
    match e {
        IrExpr::Field { table, key } => {
            read_keys[key.0 as usize] = true;
            collect_field_reads_expr(table, read_keys);
        }
        IrExpr::Index { table, key } | IrExpr::Binary { left: table, right: key, .. } => {
            collect_field_reads_expr(table, read_keys);
            collect_field_reads_expr(key, read_keys);
        }
        IrExpr::Unary { expr: inner, .. } => collect_field_reads_expr(inner, read_keys),
        IrExpr::Call(c) => {
            if let Some(m) = c.method {
                read_keys[m.0 as usize] = true;
            }
            collect_field_reads_expr(&c.callee, read_keys);
            c.args.iter().for_each(|a| collect_field_reads_expr(a, read_keys));
        }
        IrExpr::Table { fields, .. } => {
            for f in fields {
                match f {
                    IrTableField::Positional(a) | IrTableField::Named(_, a) => {
                        collect_field_reads_expr(a, read_keys);
                    }
                    IrTableField::Indexed(k, v) => {
                        collect_field_reads_expr(k, read_keys);
                        collect_field_reads_expr(v, read_keys);
                    }
                }
            }
        }
        _ => {}
    }
}

fn helper_only_field_accessed(prog: &ProgramHir, hfid: FuncId) -> bool {
    prog.funcs
        .iter()
        .enumerate()
        .all(|(fi, f)| block_helper_uses_ok(prog, fi, &f.body, hfid))
}

fn block_helper_uses_ok(prog: &ProgramHir, fi: usize, b: &IrBlock, hfid: FuncId) -> bool {
    b.stmts.iter().all(|s| stmt_helper_uses_ok(prog, fi, s, hfid))
}

fn is_helper_call(e: &IrExpr, hfid: FuncId) -> bool {
    matches!(e, IrExpr::Call(IrCall { callee, method: None, .. }) if matches!(&**callee, IrExpr::Closure(f) if *f == hfid))
}

fn stmt_helper_uses_ok(prog: &ProgramHir, fi: usize, s: &IrStmt, hfid: FuncId) -> bool {
    match s {
        IrStmt::Do(b) => block_helper_uses_ok(prog, fi, b, hfid),
        IrStmt::Local { locals, values } => {
            if values.len() == 1 && locals.len() == 1 && is_helper_call(&values[0], hfid) {
                return local_only_field_read_in_prog(prog, fi, locals[0]);
            }
            values.iter().all(|e| expr_helper_uses_ok(e, hfid))
        }
        IrStmt::Assign { targets, values } => {
            targets.iter().all(|lv| match lv {
                IrLValue::Field { table, .. } => {
                    !is_helper_call(table, hfid) && expr_helper_uses_ok(table, hfid)
                }
                IrLValue::Index { table, key } => {
                    expr_helper_uses_ok(table, hfid) && expr_helper_uses_ok(key, hfid)
                }
                _ => true,
            }) && values.iter().all(|e| expr_helper_uses_ok(e, hfid))
        }
        IrStmt::Return(vs) => vs.iter().all(|e| expr_helper_uses_ok(e, hfid)),
        IrStmt::Call(c) => {
            expr_helper_uses_ok(&c.callee, hfid) && c.args.iter().all(|e| expr_helper_uses_ok(e, hfid))
        }
        IrStmt::If { branches, else_block } => {
            branches
                .iter()
                .all(|(c, b)| expr_helper_uses_ok(c, hfid) && block_helper_uses_ok(prog, fi, b, hfid))
                && else_block.as_ref().is_none_or(|eb| block_helper_uses_ok(prog, fi, eb, hfid))
        }
        IrStmt::While { cond, body } | IrStmt::Repeat { body, cond } => {
            expr_helper_uses_ok(cond, hfid) && block_helper_uses_ok(prog, fi, body, hfid)
        }
        IrStmt::ForNum { start, stop, step, body, .. } => {
            expr_helper_uses_ok(start, hfid)
                && expr_helper_uses_ok(stop, hfid)
                && step.as_ref().is_none_or(|st| expr_helper_uses_ok(st, hfid))
                && block_helper_uses_ok(prog, fi, body, hfid)
        }
        IrStmt::ForIn { iters, body, .. } => {
            iters.iter().all(|e| expr_helper_uses_ok(e, hfid)) && block_helper_uses_ok(prog, fi, body, hfid)
        }
        IrStmt::Break => true,
    }
}

fn expr_helper_uses_ok(e: &IrExpr, hfid: FuncId) -> bool {
    if is_helper_call(e, hfid) {
        return false;
    }
    match e {
        IrExpr::Closure(fid) => *fid != hfid,
        IrExpr::Field { table, .. } => is_helper_call(table, hfid) || expr_helper_uses_ok(table, hfid),
        IrExpr::Unary { expr: inner, .. } => expr_helper_uses_ok(inner, hfid),
        IrExpr::Binary { left, right, .. } | IrExpr::Index { table: left, key: right } => {
            expr_helper_uses_ok(left, hfid) && expr_helper_uses_ok(right, hfid)
        }
        IrExpr::Call(c) => {
            expr_helper_uses_ok(&c.callee, hfid) && c.args.iter().all(|a| expr_helper_uses_ok(a, hfid))
        }
        IrExpr::Table { fields, .. } => fields.iter().all(|f| match f {
            IrTableField::Positional(a) | IrTableField::Named(_, a) => expr_helper_uses_ok(a, hfid),
            IrTableField::Indexed(k, v) => expr_helper_uses_ok(k, hfid) && expr_helper_uses_ok(v, hfid),
        }),
        _ => true,
    }
}

fn local_only_field_read_in_prog(prog: &ProgramHir, fidx: usize, lid: LocalId) -> bool {
    prog.funcs[fidx].local_reassigned[lid.0 as usize] == 0
        && prog.funcs[fidx].local_captures[lid.0 as usize] == CaptureKind::None
        && block_local_only_field_read(&prog.funcs[fidx].body, lid)
}

fn block_local_only_field_read(b: &IrBlock, lid: LocalId) -> bool {
    b.stmts.iter().all(|s| stmt_local_only_field_read(s, lid))
}

fn stmt_local_only_field_read(s: &IrStmt, lid: LocalId) -> bool {
    match s {
        IrStmt::Do(ib) => block_local_only_field_read(ib, lid),
        IrStmt::While { cond, body: ib } | IrStmt::Repeat { body: ib, cond } => {
            expr_local_only_field_read(cond, lid) && block_local_only_field_read(ib, lid)
        }
        IrStmt::ForNum { start, stop, step, body: ib, .. } => {
            expr_local_only_field_read(start, lid)
                && expr_local_only_field_read(stop, lid)
                && step.as_ref().is_none_or(|e| expr_local_only_field_read(e, lid))
                && block_local_only_field_read(ib, lid)
        }
        IrStmt::ForIn { iters, body: ib, .. } => {
            iters.iter().all(|e| expr_local_only_field_read(e, lid)) && block_local_only_field_read(ib, lid)
        }
        IrStmt::If { branches, else_block } => {
            branches
                .iter()
                .all(|(c, ib)| expr_local_only_field_read(c, lid) && block_local_only_field_read(ib, lid))
                && else_block.as_ref().is_none_or(|eb| block_local_only_field_read(eb, lid))
        }
        IrStmt::Local { values, .. } | IrStmt::Return(values) => {
            values.iter().all(|e| expr_local_only_field_read(e, lid))
        }
        IrStmt::Assign { targets, values } => {
            targets.iter().all(|lv| match lv {
                IrLValue::Field { table, .. } => {
                    !matches!(table, IrExpr::Local(l) if *l == lid)
                        && expr_local_only_field_read(table, lid)
                }
                IrLValue::Index { table, key } => {
                    expr_local_only_field_read(table, lid) && expr_local_only_field_read(key, lid)
                }
                _ => true,
            }) && values.iter().all(|e| expr_local_only_field_read(e, lid))
        }
        IrStmt::Call(c) => {
            expr_local_only_field_read(&c.callee, lid)
                && c.args.iter().all(|e| expr_local_only_field_read(e, lid))
        }
        IrStmt::Break => true,
    }
}

fn expr_local_only_field_read(e: &IrExpr, lid: LocalId) -> bool {
    match e {
        IrExpr::Local(l) => *l != lid,
        IrExpr::Field { table, .. } => {
            matches!(&**table, IrExpr::Local(l) if *l == lid) || expr_local_only_field_read(table, lid)
        }
        IrExpr::Unary { expr: inner, .. } => expr_local_only_field_read(inner, lid),
        IrExpr::Binary { left, right, .. } | IrExpr::Index { table: left, key: right } => {
            expr_local_only_field_read(left, lid) && expr_local_only_field_read(right, lid)
        }
        IrExpr::Call(c) => {
            expr_local_only_field_read(&c.callee, lid)
                && c.args.iter().all(|a| expr_local_only_field_read(a, lid))
        }
        IrExpr::Table { fields, .. } => fields.iter().all(|f| match f {
            IrTableField::Positional(a) | IrTableField::Named(_, a) => expr_local_only_field_read(a, lid),
            IrTableField::Indexed(k, v) => {
                expr_local_only_field_read(k, lid) && expr_local_only_field_read(v, lid)
            }
        }),
        _ => true,
    }
}

fn prune_loader_exports(prog: &mut ProgramHir, loader_idx: usize, read_keys: &[bool]) {
    let Some(IrStmt::Return(vs)) = prog.funcs[loader_idx].body.stmts.last_mut() else {
        return;
    };
    let [IrExpr::Table { fields, .. }] = vs.as_mut_slice() else {
        return;
    };
    if !fields.iter().all(|f| matches!(f, IrTableField::Named(_, IrExpr::Local(_) | IrExpr::Closure(_)))) {
        return;
    }
    fields.retain(|f| matches!(f, IrTableField::Named(k, _) if read_keys[k.0 as usize]));
    sweep_dead_loader_locals(prog, loader_idx);
}

fn sweep_dead_loader_locals(prog: &mut ProgramHir, loader_idx: usize) {
    let nloc = prog.funcs[loader_idx].num_locals;
    let mut live = vec![false; nloc];
    let mut visited = vec![false; prog.funcs.len()];
    for s in &prog.funcs[loader_idx].body.stmts {
        if is_loader_local_def(s).is_none() {
            mark_stmt_live_walk(prog, loader_idx, loader_idx, s, &mut live, &mut visited);
        }
    }
    let mut changed = true;
    while changed {
        changed = false;
        for s in &prog.funcs[loader_idx].body.stmts {
            if let Some(owner) = is_loader_local_def(s)
                && live[owner.0 as usize]
            {
                let before = live.clone();
                mark_stmt_live_walk(prog, loader_idx, loader_idx, s, &mut live, &mut visited);
                changed |= live != before;
            }
        }
    }
    prog.funcs[loader_idx].body.stmts.retain(|s| !is_dead_loader_stmt(s, &live));
}

fn is_pure_table_or_val(e: &IrExpr) -> bool {
    match e {
        IrExpr::Nil
        | IrExpr::Bool(_)
        | IrExpr::Int(_)
        | IrExpr::Float(_)
        | IrExpr::Str(_)
        | IrExpr::BuiltinFn(_)
        | IrExpr::BuiltinLib(_)
        | IrExpr::Closure(_) => true,
        IrExpr::Table { fields, .. } => fields.iter().all(|f| match f {
            IrTableField::Positional(a) | IrTableField::Named(_, a) => is_pure_table_or_val(a),
            IrTableField::Indexed(k, v) => is_pure_table_or_val(k) && is_pure_table_or_val(v),
        }),
        _ => false,
    }
}

fn is_loader_local_def(s: &IrStmt) -> Option<LocalId> {
    match s {
        IrStmt::Local { locals, values } if locals.len() == 1 && values.len() <= 1 => {
            values.first().is_none_or(is_pure_table_or_val).then_some(locals[0])
        }
        IrStmt::Assign { targets, values } if targets.len() == 1 && values.len() == 1 => {
            if let IrLValue::Field { table: IrExpr::Local(l), .. } = &targets[0]
                && is_pure_table_or_val(&values[0])
            {
                return Some(*l);
            }
            None
        }
        IrStmt::Call(IrCall { callee, method: None, args, .. })
            if matches!(&**callee, IrExpr::BuiltinFn(BuiltinFn::Setmetatable))
                && args.len() == 2
                && matches!(args[0], IrExpr::Local(_))
                && matches!(&args[1], IrExpr::Table { fields, .. }
                    if fields.len() == 1 && matches!(&fields[0], IrTableField::Named(_, IrExpr::Local(_)))) =>
        {
            if let IrExpr::Local(l) = args[0] { Some(l) } else { None }
        }
        _ => None,
    }
}

fn is_dead_loader_stmt(s: &IrStmt, live: &[bool]) -> bool {
    is_loader_local_def(s).is_some_and(|l| !live[l.0 as usize])
}

fn mark_stmt_live_walk(
    prog: &ProgramHir,
    loader_idx: usize,
    cur_fi: usize,
    s: &IrStmt,
    live: &mut [bool],
    visited: &mut [bool],
) {
    match s {
        IrStmt::Do(b)
        | IrStmt::While { body: b, .. }
        | IrStmt::Repeat { body: b, .. }
        | IrStmt::ForNum { body: b, .. }
        | IrStmt::ForIn { body: b, .. } => {
            if let IrStmt::While { cond, .. } | IrStmt::Repeat { cond, .. } = s {
                mark_expr_live_walk(prog, loader_idx, cur_fi, cond, live, visited);
            } else if let IrStmt::ForNum { start, stop, step, .. } = s {
                mark_expr_live_walk(prog, loader_idx, cur_fi, start, live, visited);
                mark_expr_live_walk(prog, loader_idx, cur_fi, stop, live, visited);
                if let Some(st) = step {
                    mark_expr_live_walk(prog, loader_idx, cur_fi, st, live, visited);
                }
            } else if let IrStmt::ForIn { iters, .. } = s {
                iters.iter().for_each(|e| mark_expr_live_walk(prog, loader_idx, cur_fi, e, live, visited));
            }
            b.stmts.iter().for_each(|x| mark_stmt_live_walk(prog, loader_idx, cur_fi, x, live, visited));
        }
        IrStmt::Local { values, .. } | IrStmt::Return(values) => {
            values.iter().for_each(|e| mark_expr_live_walk(prog, loader_idx, cur_fi, e, live, visited));
        }
        IrStmt::Assign { targets, values } => {
            for lv in targets {
                match lv {
                    IrLValue::Local(l) if cur_fi == loader_idx => live[l.0 as usize] = true,
                    IrLValue::Upval(u, _) => {
                        if let Some((rf, rl)) = resolve_upval_root(prog, cur_fi, *u)
                            && rf == loader_idx
                        {
                            live[rl] = true;
                        }
                    }
                    IrLValue::Field { table, .. } => {
                        mark_expr_live_walk(prog, loader_idx, cur_fi, table, live, visited);
                    }
                    IrLValue::Index { table, key } => {
                        mark_expr_live_walk(prog, loader_idx, cur_fi, table, live, visited);
                        mark_expr_live_walk(prog, loader_idx, cur_fi, key, live, visited);
                    }
                    _ => {}
                }
            }
            values.iter().for_each(|e| mark_expr_live_walk(prog, loader_idx, cur_fi, e, live, visited));
        }
        IrStmt::Call(c) => {
            mark_expr_live_walk(prog, loader_idx, cur_fi, &c.callee, live, visited);
            c.args.iter().for_each(|e| mark_expr_live_walk(prog, loader_idx, cur_fi, e, live, visited));
        }
        IrStmt::If { branches, else_block } => {
            for (c, b) in branches {
                mark_expr_live_walk(prog, loader_idx, cur_fi, c, live, visited);
                b.stmts.iter().for_each(|x| mark_stmt_live_walk(prog, loader_idx, cur_fi, x, live, visited));
            }
            if let Some(eb) = else_block {
                eb.stmts.iter().for_each(|x| mark_stmt_live_walk(prog, loader_idx, cur_fi, x, live, visited));
            }
        }
        IrStmt::Break => {}
    }
}

fn mark_expr_live_walk(
    prog: &ProgramHir,
    loader_idx: usize,
    cur_fi: usize,
    e: &IrExpr,
    live: &mut [bool],
    visited: &mut [bool],
) {
    match e {
        IrExpr::Local(l) if cur_fi == loader_idx => live[l.0 as usize] = true,
        IrExpr::Upval(u, _) => {
            if let Some((rf, rl)) = resolve_upval_root(prog, cur_fi, *u)
                && rf == loader_idx
            {
                live[rl] = true;
            }
        }
        IrExpr::Closure(fid) => {
            let fi = fid.0 as usize;
            if !visited[fi] {
                visited[fi] = true;
                for cap in &prog.funcs[fi].upvals {
                    let root = if cap.from_parent_upval {
                        resolve_upval_root(prog, fi, UpvalId(cap.source_index))
                    } else {
                        prog.funcs[fi].parent.map(|p| (p, cap.source_index as usize))
                    };
                    if let Some((rf, rl)) = root
                        && rf == loader_idx
                    {
                        live[rl] = true;
                    }
                }
                prog.funcs[fi]
                    .body
                    .stmts
                    .iter()
                    .for_each(|x| mark_stmt_live_walk(prog, loader_idx, fi, x, live, visited));
            }
        }
        IrExpr::Unary { expr: inner, .. } | IrExpr::Field { table: inner, .. } => {
            mark_expr_live_walk(prog, loader_idx, cur_fi, inner, live, visited);
        }
        IrExpr::Binary { left, right, .. } | IrExpr::Index { table: left, key: right } => {
            mark_expr_live_walk(prog, loader_idx, cur_fi, left, live, visited);
            mark_expr_live_walk(prog, loader_idx, cur_fi, right, live, visited);
        }
        IrExpr::Call(c) => {
            mark_expr_live_walk(prog, loader_idx, cur_fi, &c.callee, live, visited);
            c.args.iter().for_each(|a| mark_expr_live_walk(prog, loader_idx, cur_fi, a, live, visited));
        }
        IrExpr::Table { fields, .. } => {
            for f in fields {
                match f {
                    IrTableField::Positional(a) | IrTableField::Named(_, a) => {
                        mark_expr_live_walk(prog, loader_idx, cur_fi, a, live, visited);
                    }
                    IrTableField::Indexed(k, v) => {
                        mark_expr_live_walk(prog, loader_idx, cur_fi, k, live, visited);
                        mark_expr_live_walk(prog, loader_idx, cur_fi, v, live, visited);
                    }
                }
            }
        }
        _ => {}
    }
}
