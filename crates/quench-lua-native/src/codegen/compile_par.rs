//! Hot-function classification and parallel two-tier Cranelift compilation.

use cranelift_codegen::control::ControlPlane;
use cranelift_codegen::ir;
use cranelift_codegen::isa::TargetIsa;
use cranelift_codegen::Context;
use cranelift_module::{FuncId as ClifFuncId, Module, ModuleReloc};
use cranelift_object::ObjectModule;

use crate::hir::*;
use crate::types::ProgramFacts;

const MAX_COMPILE_THREADS: usize = 4;
const HOT_INST_WEIGHT: usize = 4;

pub(super) struct PendingFunc {
    pub(super) id: ClifFuncId,
    pub(super) func: ir::Function,
    pub(super) hot: bool,
}

struct CompiledFunc {
    id: ClifFuncId,
    align: u64,
    bytes: Vec<u8>,
    relocs: Vec<ModuleReloc>,
}

pub(super) fn compute_hot_funcs(prog: &ProgramHir, facts: &ProgramFacts) -> Vec<bool> {
    let n = prog.funcs.len();
    let mut hot = vec![false; n];
    for fi in 1..n {
        if !facts.func_reachable[fi] {
            continue;
        }
        let body = &prog.funcs[fi].body;
        if block_has_loop(body) {
            hot[fi] = true;
        }
        mark_loop_targets_block(prog, facts, fi, body, false, &mut hot);
    }
    if !hot.iter().any(|&h| h) {
        for fi in 1..n {
            if facts.func_reachable[fi] && block_calls_func(prog, facts, fi, &prog.funcs[fi].body, FuncId(fi as u32)) {
                hot[fi] = true;
            }
        }
    }
    let mut changed = true;
    while changed {
        changed = false;
        for fi in 1..n {
            if hot[fi] {
                changed |= mark_all_callees_block(prog, facts, fi, &prog.funcs[fi].body, &mut hot);
            }
        }
    }
    hot
}

fn block_has_loop(b: &IrBlock) -> bool {
    b.stmts.iter().any(|s| match s {
        IrStmt::While { .. } | IrStmt::Repeat { .. } | IrStmt::ForNum { .. } | IrStmt::ForIn { .. } => true,
        IrStmt::Do(ib) => block_has_loop(ib),
        IrStmt::If { branches, else_block } => {
            branches.iter().any(|(_, ib)| block_has_loop(ib))
                || else_block.as_ref().is_some_and(block_has_loop)
        }
        _ => false,
    })
}

fn mark_loop_targets_block(
    prog: &ProgramHir,
    facts: &ProgramFacts,
    fidx: usize,
    b: &IrBlock,
    in_loop: bool,
    hot: &mut [bool],
) {
    for s in &b.stmts {
        match s {
            IrStmt::Do(ib) => mark_loop_targets_block(prog, facts, fidx, ib, in_loop, hot),
            IrStmt::While { cond, body } | IrStmt::Repeat { body, cond } => {
                mark_expr_targets(prog, facts, fidx, cond, true, hot);
                mark_loop_targets_block(prog, facts, fidx, body, true, hot);
            }
            IrStmt::ForNum { start, stop, step, body, .. } => {
                for e in [start, stop].into_iter().chain(step) {
                    let _ = mark_expr_targets(prog, facts, fidx, e, in_loop, hot);
                }
                mark_loop_targets_block(prog, facts, fidx, body, true, hot);
            }
            IrStmt::ForIn { iters, body, .. } => {
                for e in iters {
                    let _ = mark_expr_targets(prog, facts, fidx, e, in_loop, hot);
                }
                mark_loop_targets_block(prog, facts, fidx, body, true, hot);
            }
            IrStmt::If { branches, else_block } => {
                for (c, ib) in branches {
                    let _ = mark_expr_targets(prog, facts, fidx, c, in_loop, hot);
                    mark_loop_targets_block(prog, facts, fidx, ib, in_loop, hot);
                }
                if let Some(eb) = else_block {
                    mark_loop_targets_block(prog, facts, fidx, eb, in_loop, hot);
                }
            }
            IrStmt::Assign { targets, values } => {
                if in_loop {
                    targets.iter().for_each(|lv| mark_lval_targets(prog, facts, fidx, lv, hot));
                }
                for e in values {
                    let _ = mark_expr_targets(prog, facts, fidx, e, in_loop, hot);
                }
            }
            IrStmt::Local { values, .. } | IrStmt::Return(values) => {
                for e in values {
                    let _ = mark_expr_targets(prog, facts, fidx, e, in_loop, hot);
                }
            }
            IrStmt::Call(c) => {
                if in_loop {
                    let _ = mark_call_targets(prog, facts, fidx, c, hot);
                }
                let _ = mark_expr_targets(prog, facts, fidx, &c.callee, in_loop, hot);
                for a in &c.args {
                    let _ = mark_expr_targets(prog, facts, fidx, a, in_loop, hot);
                }
            }
            IrStmt::Break => {}
        }
    }
}

fn mark_lval_targets(prog: &ProgramHir, facts: &ProgramFacts, fidx: usize, lv: &IrLValue, hot: &mut [bool]) {
    match lv {
        IrLValue::Field { table, .. } => {
            let _ = mark_expr_targets(prog, facts, fidx, table, true, hot);
        }
        IrLValue::Index { table, key } => {
            let _ = mark_expr_targets(prog, facts, fidx, table, true, hot);
            let _ = mark_expr_targets(prog, facts, fidx, key, true, hot);
        }
        _ => {}
    }
}

fn mark_expr_targets(
    prog: &ProgramHir,
    facts: &ProgramFacts,
    fidx: usize,
    e: &IrExpr,
    in_loop: bool,
    hot: &mut [bool],
) -> bool {
    let mut changed = false;
    match e {
        IrExpr::Closure(fid) if in_loop && fid.0 > 0 => {
            let i = fid.0 as usize;
            if facts.func_reachable[i] && !hot[i] {
                hot[i] = true;
                changed = true;
            }
        }
        IrExpr::Call(c) => {
            if in_loop {
                changed |= mark_call_targets(prog, facts, fidx, c, hot);
            }
            changed |= mark_expr_targets(prog, facts, fidx, &c.callee, in_loop, hot);
            for a in &c.args {
                changed |= mark_expr_targets(prog, facts, fidx, a, in_loop, hot);
            }
        }
        IrExpr::Unary { expr: i, .. } | IrExpr::Field { table: i, .. } => {
            changed |= mark_expr_targets(prog, facts, fidx, i, in_loop, hot);
        }
        IrExpr::Binary { left, right, .. } | IrExpr::Index { table: left, key: right } => {
            changed |= mark_expr_targets(prog, facts, fidx, left, in_loop, hot);
            changed |= mark_expr_targets(prog, facts, fidx, right, in_loop, hot);
        }
        IrExpr::Table { fields, .. } => {
            for f in fields {
                match f {
                    IrTableField::Positional(a) | IrTableField::Named(_, a) => {
                        changed |= mark_expr_targets(prog, facts, fidx, a, in_loop, hot);
                    }
                    IrTableField::Indexed(k, v) => {
                        changed |= mark_expr_targets(prog, facts, fidx, k, in_loop, hot);
                        changed |= mark_expr_targets(prog, facts, fidx, v, in_loop, hot);
                    }
                }
            }
        }
        _ => {}
    }
    changed
}

fn mark_call_targets(
    prog: &ProgramHir,
    facts: &ProgramFacts,
    fidx: usize,
    c: &IrCall,
    hot: &mut [bool],
) -> bool {
    let mut changed = false;
    let fid_opt = facts.call_mono_target.get(c.id as usize).copied().flatten().or_else(|| {
        if c.method.is_some() {
            return None;
        }
        match &*c.callee {
            IrExpr::Closure(fid) => Some(*fid),
            IrExpr::Local(l) => match facts.local_types[fidx][l.0 as usize] {
                crate::types::ValType::Fn(Some(fid)) => Some(fid),
                _ => None,
            },
            IrExpr::Global(g) => match facts.global_types[g.0 as usize] {
                crate::types::ValType::Fn(Some(fid)) => Some(fid),
                _ => None,
            },
            IrExpr::Upval(u, _) => match crate::resolve_clean::resolve_upval_root(prog, fidx, *u)
                .map(|(rf, rl)| facts.local_types[rf][rl])
            {
                Some(crate::types::ValType::Fn(Some(fid))) => Some(fid),
                _ => None,
            },
            _ => None,
        }
    });
    if let Some(fid) = fid_opt
        && fid.0 > 0
    {
        let i = fid.0 as usize;
        if facts.func_reachable[i] && !hot[i] {
            hot[i] = true;
            changed = true;
        }
    }
    changed
}

fn mark_all_callees_block(
    prog: &ProgramHir,
    facts: &ProgramFacts,
    fidx: usize,
    b: &IrBlock,
    hot: &mut [bool],
) -> bool {
    let mut ch = false;
    for s in &b.stmts {
        match s {
            IrStmt::Do(ib) | IrStmt::While { body: ib, .. } | IrStmt::Repeat { body: ib, .. } | IrStmt::ForNum { body: ib, .. } | IrStmt::ForIn { body: ib, .. } => {
                ch |= mark_all_callees_block(prog, facts, fidx, ib, hot);
                match s {
                    IrStmt::While { cond, .. } | IrStmt::Repeat { cond, .. } => {
                        ch |= mark_expr_targets(prog, facts, fidx, cond, true, hot);
                    }
                    IrStmt::ForNum { start, stop, step, .. } => {
                        for e in [start, stop].into_iter().chain(step) {
                            ch |= mark_expr_targets(prog, facts, fidx, e, true, hot);
                        }
                    }
                    IrStmt::ForIn { iters, .. } => {
                        for e in iters {
                            ch |= mark_expr_targets(prog, facts, fidx, e, true, hot);
                        }
                    }
                    _ => {}
                }
            }
            IrStmt::If { branches, else_block } => {
                for (c, ib) in branches {
                    ch |= mark_expr_targets(prog, facts, fidx, c, true, hot);
                    ch |= mark_all_callees_block(prog, facts, fidx, ib, hot);
                }
                if let Some(eb) = else_block {
                    ch |= mark_all_callees_block(prog, facts, fidx, eb, hot);
                }
            }
            IrStmt::Assign { targets, values } => {
                for lv in targets {
                    ch |= mark_lval_expr(prog, facts, fidx, lv, hot);
                }
                for e in values {
                    ch |= mark_expr_targets(prog, facts, fidx, e, true, hot);
                }
            }
            IrStmt::Local { values, .. } | IrStmt::Return(values) => {
                for e in values {
                    ch |= mark_expr_targets(prog, facts, fidx, e, true, hot);
                }
            }
            IrStmt::Call(c) => {
                ch |= mark_call_targets(prog, facts, fidx, c, hot);
                ch |= mark_expr_targets(prog, facts, fidx, &c.callee, true, hot);
                for a in &c.args {
                    ch |= mark_expr_targets(prog, facts, fidx, a, true, hot);
                }
            }
            IrStmt::Break => {}
        }
    }
    ch
}

fn mark_lval_expr(prog: &ProgramHir, facts: &ProgramFacts, fidx: usize, lv: &IrLValue, hot: &mut [bool]) -> bool {
    match lv {
        IrLValue::Field { table, .. } => mark_expr_targets(prog, facts, fidx, table, true, hot),
        IrLValue::Index { table, key } => {
            mark_expr_targets(prog, facts, fidx, table, true, hot)
                | mark_expr_targets(prog, facts, fidx, key, true, hot)
        }
        _ => false,
    }
}

fn block_calls_func(prog: &ProgramHir, facts: &ProgramFacts, fidx: usize, b: &IrBlock, target: FuncId) -> bool {
    let mut tmp = vec![false; prog.funcs.len()];
    mark_all_callees_block(prog, facts, fidx, b, &mut tmp);
    tmp[target.0 as usize]
}

fn compile_one(isa: &dyn TargetIsa, pf: PendingFunc) -> Result<CompiledFunc, String> {
    let mut cctx = Context::for_function(pf.func);
    let mut ctrl = ControlPlane::default();
    cctx.compile(isa, &mut ctrl).map_err(|e| format!("{e:?}"))?;
    let res = cctx.compiled_code().ok_or_else(|| "missing compiled code".to_owned())?;
    let align = res.buffer.min_alignment as u64;
    let bytes = res.buffer.data().to_vec();
    let relocs = res
        .buffer
        .relocs()
        .iter()
        .map(|r| ModuleReloc::from_mach_reloc(r, &cctx.func, pf.id))
        .collect();
    Ok(CompiledFunc { id: pf.id, align, bytes, relocs })
}

pub(super) fn compile_and_define_all(
    module: &mut ObjectModule,
    isa_opt: &dyn TargetIsa,
    isa_fast: &dyn TargetIsa,
    mut pending: Vec<PendingFunc>,
) -> Result<(), String> {
    let mut compiled = if pending.len() <= 2 {
        let mut out = Vec::with_capacity(pending.len());
        for pf in pending {
            let isa = if pf.hot { isa_opt } else { isa_fast };
            out.push(compile_one(isa, pf)?);
        }
        out
    } else {
        pending.sort_by_key(|pf| {
            let w = if pf.hot { HOT_INST_WEIGHT } else { 1 };
            std::cmp::Reverse(w * pf.func.dfg.num_insts())
        });
        let n_threads = std::thread::available_parallelism()
            .map_or(1, |n| n.get())
            .min(MAX_COMPILE_THREADS)
            .min(pending.len());
        let mut buckets: Vec<Vec<PendingFunc>> = (0..n_threads).map(|_| Vec::new()).collect();
        for (i, pf) in pending.into_iter().enumerate() {
            buckets[i % n_threads].push(pf);
        }
        let results: Vec<Result<Vec<CompiledFunc>, String>> = std::thread::scope(|s| {
            let handles: Vec<_> = buckets
                .into_iter()
                .map(|bucket| {
                    s.spawn(move || {
                        let mut out = Vec::with_capacity(bucket.len());
                        for pf in bucket {
                            let isa = if pf.hot { isa_opt } else { isa_fast };
                            out.push(compile_one(isa, pf)?);
                        }
                        Ok(out)
                    })
                })
                .collect();
            handles.into_iter().map(|h| h.join().unwrap_or_else(|_| Err("compile worker panicked".to_owned()))).collect()
        });
        let mut out = Vec::new();
        for r in results {
            out.extend(r?);
        }
        out
    };
    compiled.sort_by_key(|cf| cf.id.as_u32());
    for cf in compiled {
        module.define_function_bytes(cf.id, cf.align, &cf.bytes, &cf.relocs).map_err(|e| e.to_string())?;
    }
    Ok(())
}
