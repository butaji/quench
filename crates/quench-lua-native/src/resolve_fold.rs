//! HIR constant propagation, truthiness/if-branch pruning, and dead module entry elimination.

use quench_lua::ast::{BinOp, UnOp};

use crate::hir::*;
use crate::resolve_post::{fold_builtin_global, fold_lib_field};

const MAX_FOLD_PASSES: usize = 4;

pub(crate) fn optimize(prog: &mut ProgramHir) {
    run_fold_loop(prog);
    crate::resolve_modules::optimize_modules(prog);
    crate::resolve_clean::flatten_do_blocks(prog);
    run_fold_loop(prog);
    crate::resolve_clean::post_fold_cleanup(prog);
}

pub(crate) fn run_fold_loop(prog: &mut ProgramHir) {
    for _ in 0..MAX_FOLD_PASSES {
        let mut changed = fold_globals_and_branches(prog);
        let consts = collect_const_locals(prog);
        changed |= substitute_const_locals(prog, &consts);
        if !changed {
            break;
        }
    }
}

fn fold_globals_and_branches(prog: &mut ProgramHir) -> bool {
    let mut changed = false;
    for fidx in 0..prog.funcs.len() {
        let mut body = std::mem::replace(&mut prog.funcs[fidx].body, IrBlock { stmts: Vec::new() });
        changed |= fold_block(prog, &mut body);
        prog.funcs[fidx].body = body;
    }
    changed
}

fn fold_block(prog: &ProgramHir, block: &mut IrBlock) -> bool {
    let mut changed = false;
    for stmt in &mut block.stmts {
        changed |= fold_stmt(prog, stmt);
    }
    changed
}

fn fold_stmt(prog: &ProgramHir, stmt: &mut IrStmt) -> bool {
    match stmt {
        IrStmt::Do(b) => fold_block(prog, b),
        IrStmt::Assign { targets, values } => {
            let mut ch = false;
            targets.iter_mut().for_each(|lv| ch |= fold_lvalue(prog, lv));
            values.iter_mut().for_each(|e| ch |= fold_expr(prog, e));
            ch
        }
        IrStmt::Local { values, .. } | IrStmt::Return(values) => {
            let mut ch = false;
            values.iter_mut().for_each(|e| ch |= fold_expr(prog, e));
            ch
        }
        IrStmt::Call(call) => {
            let mut ch = fold_expr(prog, &mut call.callee);
            call.args.iter_mut().for_each(|e| ch |= fold_expr(prog, e));
            ch
        }
        IrStmt::If { .. } => fold_if_stmt(prog, stmt),
        _ => fold_stmt_loops(prog, stmt),
    }
}

fn fold_lvalue(prog: &ProgramHir, lv: &mut IrLValue) -> bool {
    match lv {
        IrLValue::Field { table, .. } => fold_expr(prog, table),
        IrLValue::Index { table, key } => fold_expr(prog, table) | fold_expr(prog, key),
        _ => false,
    }
}

fn fold_stmt_loops(prog: &ProgramHir, stmt: &mut IrStmt) -> bool {
    match stmt {
        IrStmt::While { cond, body } | IrStmt::Repeat { body, cond } => {
            fold_expr(prog, cond) | fold_block(prog, body)
        }
        IrStmt::ForNum { start, stop, step, body, .. } => {
            let mut ch = fold_expr(prog, start) | fold_expr(prog, stop);
            if let Some(s) = step {
                ch |= fold_expr(prog, s);
            }
            ch | fold_block(prog, body)
        }
        IrStmt::ForIn { iters, body, .. } => {
            let mut ch = false;
            iters.iter_mut().for_each(|e| ch |= fold_expr(prog, e));
            ch | fold_block(prog, body)
        }
        _ => false,
    }
}

fn fold_if_stmt(prog: &ProgramHir, out_stmt: &mut IrStmt) -> bool {
    let IrStmt::If { branches, else_block } = out_stmt else {
        return false;
    };
    let mut changed = false;
    let orig_branches = std::mem::take(branches);
    let mut orig_else = else_block.take();
    let mut kept = Vec::with_capacity(orig_branches.len());
    for (mut cond, mut body) in orig_branches {
        changed |= fold_expr(prog, &mut cond);
        changed |= fold_block(prog, &mut body);
        match const_truthiness(&cond) {
            Some(false) => changed = true,
            Some(true) => {
                changed = true;
                if kept.is_empty() {
                    *out_stmt = IrStmt::Do(body);
                    return true;
                }
                orig_else = Some(body);
                break;
            }
            None => kept.push((cond, body)),
        }
    }
    if let Some(eb) = &mut orig_else {
        changed |= fold_block(prog, eb);
    }
    if kept.is_empty() {
        *out_stmt = IrStmt::Do(orig_else.unwrap_or(IrBlock { stmts: Vec::new() }));
        return true;
    }
    *branches = kept;
    *else_block = orig_else;
    changed
}

fn fold_expr(prog: &ProgramHir, expr: &mut IrExpr) -> bool {
    match expr {
        IrExpr::Global(gid) if prog.global_mutated[gid.0 as usize] == 0 => {
            if let Some(rep) = fold_builtin_global(&prog.global_names[gid.0 as usize]) {
                *expr = rep;
                return true;
            }
            false
        }
        IrExpr::Unary { op, expr: inner } => {
            let mut ch = fold_expr(prog, inner);
            if *op == UnOp::Not
                && let Some(b) = const_truthiness(inner)
            {
                *expr = IrExpr::Bool(!b);
                ch = true;
            }
            ch
        }
        IrExpr::Binary { .. } => fold_binary_expr(prog, expr),
        IrExpr::Table { fields, .. } => fold_table_fields(prog, fields),
        IrExpr::Call(call) => {
            let mut ch = fold_expr(prog, &mut call.callee);
            call.args.iter_mut().for_each(|e| ch |= fold_expr(prog, e));
            ch
        }
        IrExpr::Index { table, key } => fold_expr(prog, table) | fold_expr(prog, key),
        IrExpr::Field { table, key } => {
            let ch = fold_expr(prog, table);
            if let IrExpr::BuiltinLib(lib) = **table
                && let Some(rep) = fold_lib_field(lib, &prog.strings[key.0 as usize])
            {
                *expr = rep;
                return true;
            }
            ch
        }
        _ => false,
    }
}

fn fold_binary_expr(prog: &ProgramHir, expr: &mut IrExpr) -> bool {
    let IrExpr::Binary { op, left, right } = expr else {
        return false;
    };
    let mut ch = fold_expr(prog, left) | fold_expr(prog, right);
    if matches!(*op, BinOp::Or | BinOp::And)
        && let Some(truth) = const_truthiness(left)
    {
        let keep_left = (*op == BinOp::Or && truth) || (*op == BinOp::And && !truth);
        let dummy = IrExpr::Nil;
        let rep = std::mem::replace(if keep_left { &mut **left } else { &mut **right }, dummy);
        *expr = rep;
        return true;
    }
    if let Some(folded) = fold_const_str_cmp(prog, *op, left, right) {
        *expr = folded;
        ch = true;
    }
    ch
}

fn fold_table_fields(prog: &ProgramHir, fields: &mut [IrTableField]) -> bool {
    let mut ch = false;
    for f in fields {
        match f {
            IrTableField::Positional(e) | IrTableField::Named(_, e) => ch |= fold_expr(prog, e),
            IrTableField::Indexed(k, v) => ch |= fold_expr(prog, k) | fold_expr(prog, v),
        }
    }
    ch
}

fn const_truthiness(expr: &IrExpr) -> Option<bool> {
    match expr {
        IrExpr::Nil | IrExpr::Bool(false) => Some(false),
        IrExpr::Bool(true)
        | IrExpr::Int(_)
        | IrExpr::Float(_)
        | IrExpr::Str(_)
        | IrExpr::BuiltinFn(_)
        | IrExpr::BuiltinLib(_)
        | IrExpr::Closure(_) => Some(true),
        _ => None,
    }
}

fn fold_const_str_cmp(prog: &ProgramHir, op: BinOp, left: &IrExpr, right: &IrExpr) -> Option<IrExpr> {
    let (IrExpr::Str(a), IrExpr::Str(b)) = (left, right) else {
        return None;
    };
    let sa = prog.strings[a.0 as usize].as_slice();
    let sb = prog.strings[b.0 as usize].as_slice();
    let res = match op {
        BinOp::Lt => sa < sb,
        BinOp::Le => sa <= sb,
        BinOp::Gt => sa > sb,
        BinOp::Ge => sa >= sb,
        BinOp::Eq => sa == sb,
        BinOp::Ne => sa != sb,
        _ => return None,
    };
    Some(IrExpr::Bool(res))
}

fn is_foldable_const(prog: &ProgramHir, expr: &IrExpr) -> bool {
    match expr {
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

fn collect_const_locals(prog: &ProgramHir) -> Vec<Vec<Option<IrExpr>>> {
    let mut out = Vec::with_capacity(prog.funcs.len());
    for f in &prog.funcs {
        let mut slot = vec![None; f.num_locals];
        collect_consts_in_block(prog, f, &f.body, &mut slot);
        out.push(slot);
    }
    out
}

fn collect_consts_in_block(prog: &ProgramHir, f: &FuncHir, block: &IrBlock, slot: &mut [Option<IrExpr>]) {
    for stmt in &block.stmts {
        match stmt {
            IrStmt::Do(b) | IrStmt::While { body: b, .. } | IrStmt::Repeat { body: b, .. } | IrStmt::ForNum { body: b, .. } | IrStmt::ForIn { body: b, .. } => {
                collect_consts_in_block(prog, f, b, slot);
            }
            IrStmt::If { branches, else_block } => {
                branches.iter().for_each(|(_, b)| collect_consts_in_block(prog, f, b, slot));
                if let Some(eb) = else_block {
                    collect_consts_in_block(prog, f, eb, slot);
                }
            }
            IrStmt::Local { locals, values } => record_local_consts(prog, f, locals, values, slot),
            _ => {}
        }
    }
}

fn record_local_consts(prog: &ProgramHir, f: &FuncHir, locals: &[LocalId], values: &[IrExpr], slot: &mut [Option<IrExpr>]) {
    let trailing_call = !values.is_empty() && locals.len() > values.len() && values.last().is_some_and(IrExpr::is_call);
    for (idx, lid) in locals.iter().enumerate() {
        let li = lid.0 as usize;
        if f.local_reassigned[li] != 0 || f.params.contains(lid) {
            continue;
        }
        if trailing_call && idx + 1 >= values.len() {
            continue;
        }
        let val = values.get(idx).unwrap_or(&IrExpr::Nil);
        if is_foldable_const(prog, val) {
            slot[li] = Some(val.clone());
        }
    }
}

fn substitute_const_locals(prog: &mut ProgramHir, consts: &[Vec<Option<IrExpr>>]) -> bool {
    let mut changed = false;
    for fidx in 0..prog.funcs.len() {
        let mut body = std::mem::replace(&mut prog.funcs[fidx].body, IrBlock { stmts: Vec::new() });
        changed |= subst_block(prog, fidx, consts, &mut body);
        prog.funcs[fidx].body = body;
    }
    changed
}

fn subst_block(prog: &ProgramHir, fidx: usize, consts: &[Vec<Option<IrExpr>>], block: &mut IrBlock) -> bool {
    let mut ch = false;
    for s in &mut block.stmts {
        ch |= subst_stmt(prog, fidx, consts, s);
    }
    ch
}

fn subst_stmt(prog: &ProgramHir, fidx: usize, consts: &[Vec<Option<IrExpr>>], stmt: &mut IrStmt) -> bool {
    match stmt {
        IrStmt::Do(b) => subst_block(prog, fidx, consts, b),
        IrStmt::Assign { targets, values } => {
            let mut ch = false;
            targets.iter_mut().for_each(|lv| ch |= subst_lvalue(prog, fidx, consts, lv));
            values.iter_mut().for_each(|e| ch |= subst_expr(prog, fidx, consts, e));
            ch
        }
        IrStmt::Local { values, .. } | IrStmt::Return(values) => {
            let mut ch = false;
            values.iter_mut().for_each(|e| ch |= subst_expr(prog, fidx, consts, e));
            ch
        }
        IrStmt::Call(call) => {
            let mut ch = subst_expr(prog, fidx, consts, &mut call.callee);
            call.args.iter_mut().for_each(|e| ch |= subst_expr(prog, fidx, consts, e));
            ch
        }
        IrStmt::If { branches, else_block } => {
            let mut ch = false;
            for (c, b) in branches {
                ch |= subst_expr(prog, fidx, consts, c) | subst_block(prog, fidx, consts, b);
            }
            if let Some(eb) = else_block {
                ch |= subst_block(prog, fidx, consts, eb);
            }
            ch
        }
        IrStmt::While { cond, body } | IrStmt::Repeat { body, cond } => {
            subst_expr(prog, fidx, consts, cond) | subst_block(prog, fidx, consts, body)
        }
        IrStmt::ForNum { start, stop, step, body, .. } => {
            let mut ch = subst_expr(prog, fidx, consts, start) | subst_expr(prog, fidx, consts, stop);
            if let Some(s) = step {
                ch |= subst_expr(prog, fidx, consts, s);
            }
            ch | subst_block(prog, fidx, consts, body)
        }
        IrStmt::ForIn { iters, body, .. } => {
            let mut ch = false;
            iters.iter_mut().for_each(|e| ch |= subst_expr(prog, fidx, consts, e));
            ch | subst_block(prog, fidx, consts, body)
        }
        IrStmt::Break => false,
    }
}

fn subst_lvalue(prog: &ProgramHir, fidx: usize, consts: &[Vec<Option<IrExpr>>], lv: &mut IrLValue) -> bool {
    match lv {
        IrLValue::Field { table, .. } => subst_expr(prog, fidx, consts, table),
        IrLValue::Index { table, key } => {
            subst_expr(prog, fidx, consts, table) | subst_expr(prog, fidx, consts, key)
        }
        _ => false,
    }
}

fn subst_expr(prog: &ProgramHir, fidx: usize, consts: &[Vec<Option<IrExpr>>], expr: &mut IrExpr) -> bool {
    match expr {
        IrExpr::Local(lid) => {
            if let Some(c) = &consts[fidx][lid.0 as usize] {
                *expr = c.clone();
                return true;
            }
            false
        }
        IrExpr::Upval(uid, false) => {
            if let Some((rf, rl)) = resolve_upval_root(prog, fidx, *uid)
                && let Some(c) = &consts[rf][rl]
            {
                *expr = c.clone();
                return true;
            }
            false
        }
        IrExpr::Unary { expr: inner, .. } | IrExpr::Field { table: inner, .. } => {
            subst_expr(prog, fidx, consts, inner)
        }
        IrExpr::Binary { left, right, .. } | IrExpr::Index { table: left, key: right } => {
            subst_expr(prog, fidx, consts, left) | subst_expr(prog, fidx, consts, right)
        }
        IrExpr::Call(call) => {
            let mut ch = subst_expr(prog, fidx, consts, &mut call.callee);
            call.args.iter_mut().for_each(|e| ch |= subst_expr(prog, fidx, consts, e));
            ch
        }
        IrExpr::Table { fields, .. } => {
            let mut ch = false;
            for f in fields {
                match f {
                    IrTableField::Positional(e) | IrTableField::Named(_, e) => ch |= subst_expr(prog, fidx, consts, e),
                    IrTableField::Indexed(k, v) => {
                        ch |= subst_expr(prog, fidx, consts, k) | subst_expr(prog, fidx, consts, v);
                    }
                }
            }
            ch
        }
        _ => false,
    }
}

fn resolve_upval_root(prog: &ProgramHir, mut fidx: usize, mut uid: UpvalId) -> Option<(usize, usize)> {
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
