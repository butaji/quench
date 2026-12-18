//! Static HIR call and temporary-root capacity scanner for Cranelift frames.

use super::func::TEMP_ROOT_HEADROOM;
use crate::hir::*;

const MIN_TEMP_ROOT_FLOOR: usize = 4;

pub(super) fn block_has_calls(block: &IrBlock) -> bool {
    block.stmts.iter().any(stmt_has_calls)
}

fn stmt_has_calls(stmt: &IrStmt) -> bool {
    match stmt {
        IrStmt::Do(b) => block_has_calls(b),
        IrStmt::Call(_) | IrStmt::ForIn { .. } => true,
        IrStmt::Assign { targets, values } => {
            targets.iter().any(lvalue_has_calls) || values.iter().any(expr_has_calls)
        }
        IrStmt::Local { values, .. } | IrStmt::Return(values) => values.iter().any(expr_has_calls),
        IrStmt::If { branches, else_block } => {
            branches.iter().any(|(c, b)| expr_has_calls(c) || block_has_calls(b))
                || else_block.as_ref().is_some_and(block_has_calls)
        }
        IrStmt::While { cond, body } | IrStmt::Repeat { body, cond } => {
            expr_has_calls(cond) || block_has_calls(body)
        }
        IrStmt::ForNum { start, stop, step, body, .. } => {
            expr_has_calls(start)
                || expr_has_calls(stop)
                || step.as_ref().is_some_and(expr_has_calls)
                || block_has_calls(body)
        }
        IrStmt::Break => false,
    }
}

fn lvalue_has_calls(lv: &IrLValue) -> bool {
    match lv {
        IrLValue::Field { table, .. } => expr_has_calls(table),
        IrLValue::Index { table, key } => expr_has_calls(table) || expr_has_calls(key),
        IrLValue::Local(_) | IrLValue::Upval(..) | IrLValue::Global(_) => false,
    }
}

fn expr_has_calls(e: &IrExpr) -> bool {
    match e {
        IrExpr::Call(_) => true,
        IrExpr::Unary { expr, .. } | IrExpr::Field { table: expr, .. } => expr_has_calls(expr),
        IrExpr::Binary { left, right, .. } | IrExpr::Index { table: left, key: right } => {
            expr_has_calls(left) || expr_has_calls(right)
        }
        IrExpr::Table { fields, .. } => fields.iter().any(|f| match f {
            IrTableField::Positional(v) | IrTableField::Named(_, v) => expr_has_calls(v),
            IrTableField::Indexed(k, v) => expr_has_calls(k) || expr_has_calls(v),
        }),
        _ => false,
    }
}

pub(super) fn block_temp_roots(block: &IrBlock) -> usize {
    block.stmts.iter().map(stmt_temp_roots).max().unwrap_or(0)
}

fn stmt_temp_roots(stmt: &IrStmt) -> usize {
    match stmt {
        IrStmt::Do(b) => block_temp_roots(b),
        IrStmt::Call(c) => call_temp_roots(c),
        IrStmt::Local { values, .. } => exprs_temp_roots(values),
        IrStmt::Assign { targets, values } => targets.len() * TEMP_ROOT_HEADROOM + exprs_temp_roots(values),
        IrStmt::Return(vs) => exprs_temp_roots(vs),
        IrStmt::ForIn { vars, iters, body } => {
            (vars.len() + exprs_temp_roots(iters)).max(block_temp_roots(body))
        }
        IrStmt::If { branches, else_block } => branches
            .iter()
            .map(|(c, b)| expr_temp_roots(c).max(block_temp_roots(b)))
            .chain(else_block.iter().map(block_temp_roots))
            .max()
            .unwrap_or(0),
        IrStmt::While { cond, body } | IrStmt::Repeat { body, cond } => {
            expr_temp_roots(cond).max(block_temp_roots(body))
        }
        IrStmt::ForNum { start, stop, step, body, .. } => expr_temp_roots(start)
            .max(expr_temp_roots(stop))
            .max(step.as_ref().map_or(0, expr_temp_roots))
            .max(block_temp_roots(body)),
        IrStmt::Break => 0,
    }
}

fn call_temp_roots(c: &IrCall) -> usize {
    1 + c.args.len() + expr_temp_roots(&c.callee) + c.args.iter().map(expr_temp_roots).max().unwrap_or(0)
}

fn exprs_temp_roots(vs: &[IrExpr]) -> usize {
    vs.len() + vs.iter().map(expr_temp_roots).max().unwrap_or(0)
}

fn expr_temp_roots(e: &IrExpr) -> usize {
    match e {
        IrExpr::Call(c) => call_temp_roots(c),
        IrExpr::Unary { expr, .. } => expr_temp_roots(expr),
        IrExpr::Binary { left, right, .. } => expr_temp_roots(left).max(expr_temp_roots(right)) + 1,
        IrExpr::Field { table, .. } => expr_temp_roots(table) + 1,
        IrExpr::Index { table, key } => expr_temp_roots(table) + expr_temp_roots(key) + 1,
        IrExpr::Table { fields, .. } => 1 + fields.len().min(MIN_TEMP_ROOT_FLOOR),
        IrExpr::Closure(_) => 1,
        _ => 0,
    }
}

pub(super) fn expr_cannot_alloc(e: &IrExpr) -> bool {
    matches!(
        e,
        IrExpr::Local(_)
            | IrExpr::Upval(..)
            | IrExpr::Global(_)
            | IrExpr::Nil
            | IrExpr::Bool(_)
            | IrExpr::Int(_)
            | IrExpr::Float(_)
            | IrExpr::Str(_)
            | IrExpr::BuiltinFn(_)
    )
}

fn is_non_alloc_builtin_cg(bf: BuiltinFn) -> bool {
    matches!(
        bf,
        BuiltinFn::MathAbs
            | BuiltinFn::MathFloor
            | BuiltinFn::MathCeil
            | BuiltinFn::MathSqrt
            | BuiltinFn::MathSin
            | BuiltinFn::MathCos
            | BuiltinFn::MathMin
            | BuiltinFn::MathMax
            | BuiltinFn::MathFmod
            | BuiltinFn::BitBand
            | BuiltinFn::BitBor
            | BuiltinFn::BitBxor
            | BuiltinFn::BitBnot
            | BuiltinFn::BitLshift
            | BuiltinFn::BitRshift
            | BuiltinFn::Rawlen
            | BuiltinFn::Rawequal
            | BuiltinFn::Assert
    )
}

pub(super) fn block_may_alloc(
    prog: &ProgramHir,
    facts: &crate::types::ProgramFacts,
    fidx: usize,
    b: &IrBlock,
) -> bool {
    b.stmts.iter().any(|s| stmt_may_alloc(prog, facts, fidx, s))
}

fn stmt_may_alloc(
    prog: &ProgramHir,
    facts: &crate::types::ProgramFacts,
    fidx: usize,
    s: &IrStmt,
) -> bool {
    match s {
        IrStmt::Do(ib) => block_may_alloc(prog, facts, fidx, ib),
        IrStmt::Assign { targets, values } => {
            targets.iter().any(|lv| lvalue_may_alloc(prog, facts, fidx, lv))
                || values.iter().any(|e| expr_may_alloc(prog, facts, fidx, e))
        }
        IrStmt::Local { values, .. } | IrStmt::Return(values) => {
            values.iter().any(|e| expr_may_alloc(prog, facts, fidx, e))
        }
        IrStmt::Call(c) => call_may_alloc(prog, facts, fidx, c),
        IrStmt::If { branches, else_block } => {
            branches.iter().any(|(c, ib)| expr_may_alloc(prog, facts, fidx, c) || block_may_alloc(prog, facts, fidx, ib))
                || else_block.as_ref().is_some_and(|ib| block_may_alloc(prog, facts, fidx, ib))
        }
        IrStmt::While { cond, body } | IrStmt::Repeat { body, cond } => {
            expr_may_alloc(prog, facts, fidx, cond) || block_may_alloc(prog, facts, fidx, body)
        }
        IrStmt::ForNum { start, stop, step, body, .. } => {
            expr_may_alloc(prog, facts, fidx, start)
                || expr_may_alloc(prog, facts, fidx, stop)
                || step.as_ref().is_some_and(|e| expr_may_alloc(prog, facts, fidx, e))
                || block_may_alloc(prog, facts, fidx, body)
        }
        IrStmt::ForIn { .. } => true,
        IrStmt::Break => false,
    }
}

fn lvalue_may_alloc(
    prog: &ProgramHir,
    facts: &crate::types::ProgramFacts,
    fidx: usize,
    lv: &IrLValue,
) -> bool {
    match lv {
        IrLValue::Index { .. } => true,
        IrLValue::Field { table, key } => {
            if expr_may_alloc(prog, facts, fidx, table) {
                return true;
            }
            let ty = match table {
                IrExpr::Local(l) => facts.local_types[fidx][l.0 as usize],
                IrExpr::Global(g) => facts.global_types[g.0 as usize],
                _ => return true,
            };
            let direct_struct = matches!(
                ty,
                crate::types::ValType::Struct(sid, _) if facts.find_struct_field(sid, *key).is_some()
            );
            let direct_sized = matches!(ty, crate::types::ValType::SizedArr(sk, _, _) if sk == *key);
            !(direct_struct || direct_sized)
        }
        _ => false,
    }
}

fn expr_may_alloc(
    prog: &ProgramHir,
    facts: &crate::types::ProgramFacts,
    fidx: usize,
    e: &IrExpr,
) -> bool {
    match e {
        IrExpr::Table { .. } | IrExpr::BuiltinLib(_) => true,
        IrExpr::Closure(fid) => !prog.funcs[fid.0 as usize].upvals.is_empty(),
        IrExpr::Binary { op: quench_lua::ast::BinOp::Concat, .. } => true,
        IrExpr::Field { .. } | IrExpr::Index { .. } if facts.has_fn_index_metamethod => true,
        IrExpr::Field { table, .. } | IrExpr::Unary { expr: table, .. } => {
            expr_may_alloc(prog, facts, fidx, table)
        }
        IrExpr::Binary { left, right, .. } | IrExpr::Index { table: left, key: right } => {
            expr_may_alloc(prog, facts, fidx, left) || expr_may_alloc(prog, facts, fidx, right)
        }
        IrExpr::Call(c) => call_may_alloc(prog, facts, fidx, c),
        _ => false,
    }
}

fn call_may_alloc(
    prog: &ProgramHir,
    facts: &crate::types::ProgramFacts,
    fidx: usize,
    c: &IrCall,
) -> bool {
    if expr_may_alloc(prog, facts, fidx, &c.callee)
        || c.args.iter().any(|a| expr_may_alloc(prog, facts, fidx, a))
    {
        return true;
    }
    if facts.has_fn_index_metamethod && c.method.is_some() {
        return true;
    }
    if c.method.is_none() {
        if let IrExpr::BuiltinFn(bf) = *c.callee {
            return !is_non_alloc_builtin_cg(bf);
        }
        if let Some(bf) = resolve_builtin_ty(prog, facts, fidx, &c.callee)
            && is_non_alloc_builtin_cg(bf)
        {
            return false;
        }
    }
    if let Some(Some(fid)) = facts.call_mono_target.get(c.id as usize)
        && (facts.call_direct_no_pic[c.id as usize] || facts.call_all_sites_mono[c.id as usize])
    {
        return facts.func_may_alloc[fid.0 as usize];
    }
    true
}

fn resolve_builtin_ty(
    prog: &ProgramHir,
    facts: &crate::types::ProgramFacts,
    fidx: usize,
    callee: &IrExpr,
) -> Option<BuiltinFn> {
    match callee {
        IrExpr::Local(l) => match facts.local_types[fidx][l.0 as usize] {
            crate::types::ValType::Builtin(bf) => Some(bf),
            _ => None,
        },
        IrExpr::Upval(u, false) => {
            let mut cf = fidx;
            let mut cu = u.0 as usize;
            loop {
                let cap = prog.funcs[cf].upvals.get(cu)?;
                let parent = prog.funcs[cf].parent?;
                if !cap.from_parent_upval {
                    return match facts.local_types[parent][cap.source_index as usize] {
                        crate::types::ValType::Builtin(bf) => Some(bf),
                        _ => None,
                    };
                }
                cf = parent;
                cu = cap.source_index as usize;
            }
        }
        _ => None,
    }
}

pub(super) fn collect_non_alloc_locals(
    prog: &ProgramHir,
    facts: &crate::types::ProgramFacts,
    fidx: usize,
) -> Vec<bool> {
    let f = &prog.funcs[fidx];
    let mut out = vec![false; f.num_locals];
    mark_non_alloc_block(prog, facts, fidx, &f.body, false, &mut out);
    for p in &f.params {
        out[p.0 as usize] = false;
    }
    out
}

fn mark_non_alloc_block(
    prog: &ProgramHir,
    facts: &crate::types::ProgramFacts,
    fidx: usize,
    b: &IrBlock,
    in_no_alloc: bool,
    out: &mut [bool],
) {
    let here_no_alloc = in_no_alloc || !block_may_alloc(prog, facts, fidx, b);
    for s in &b.stmts {
        match s {
            IrStmt::Local { locals, .. } if here_no_alloc => {
                for l in locals {
                    out[l.0 as usize] = true;
                }
            }
            IrStmt::Do(ib) | IrStmt::While { body: ib, .. } | IrStmt::Repeat { body: ib, .. } | IrStmt::ForNum { body: ib, .. } | IrStmt::ForIn { body: ib, .. } => {
                mark_non_alloc_block(prog, facts, fidx, ib, here_no_alloc, out);
            }
            IrStmt::If { branches, else_block } => {
                branches.iter().for_each(|(_, ib)| mark_non_alloc_block(prog, facts, fidx, ib, here_no_alloc, out));
                if let Some(eb) = else_block {
                    mark_non_alloc_block(prog, facts, fidx, eb, here_no_alloc, out);
                }
            }
            _ => {}
        }
    }
}
