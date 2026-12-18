//! Post-pass on HIR: mutable upvalue boxing propagation, unmutated stdlib folding, and dead string-branch pruning.

use crate::hir::*;
use crate::resolve::Resolver;

const VERSION_STR_ID: StrId = StrId(0);

const BUILTIN_GLOBAL_FNS: &[(&str, BuiltinFn)] = &[
    ("print", BuiltinFn::Print),
    ("error", BuiltinFn::Error),
    ("assert", BuiltinFn::Assert),
    ("pcall", BuiltinFn::Pcall),
    ("tonumber", BuiltinFn::Tonumber),
    ("tostring", BuiltinFn::Tostring),
    ("type", BuiltinFn::Type),
    ("next", BuiltinFn::Next),
    ("pairs", BuiltinFn::Pairs),
    ("ipairs", BuiltinFn::Ipairs),
    ("setmetatable", BuiltinFn::Setmetatable),
    ("getmetatable", BuiltinFn::Getmetatable),
    ("select", BuiltinFn::Select),
    ("rawget", BuiltinFn::Rawget),
    ("rawset", BuiltinFn::Rawset),
    ("rawequal", BuiltinFn::Rawequal),
    ("rawlen", BuiltinFn::Rawlen),
    ("require", BuiltinFn::Require),
];

const BUILTIN_GLOBAL_LIBS: &[(&str, BuiltinLib)] = &[
    ("math", BuiltinLib::Math),
    ("table", BuiltinLib::Table),
    ("string", BuiltinLib::String),
    ("bit", BuiltinLib::Bit),
    ("bit32", BuiltinLib::Bit),
    ("io", BuiltinLib::Io),
];

const LIB_FN_FIELDS: &[(BuiltinLib, &[u8], BuiltinFn)] = &[
    (BuiltinLib::Math, b"abs", BuiltinFn::MathAbs),
    (BuiltinLib::Math, b"floor", BuiltinFn::MathFloor),
    (BuiltinLib::Math, b"ceil", BuiltinFn::MathCeil),
    (BuiltinLib::Math, b"sqrt", BuiltinFn::MathSqrt),
    (BuiltinLib::Math, b"sin", BuiltinFn::MathSin),
    (BuiltinLib::Math, b"cos", BuiltinFn::MathCos),
    (BuiltinLib::Math, b"min", BuiltinFn::MathMin),
    (BuiltinLib::Math, b"max", BuiltinFn::MathMax),
    (BuiltinLib::Math, b"fmod", BuiltinFn::MathFmod),
    (BuiltinLib::Math, b"type", BuiltinFn::MathType),
    (BuiltinLib::Bit, b"band", BuiltinFn::BitBand),
    (BuiltinLib::Bit, b"bor", BuiltinFn::BitBor),
    (BuiltinLib::Bit, b"bxor", BuiltinFn::BitBxor),
    (BuiltinLib::Bit, b"bnot", BuiltinFn::BitBnot),
    (BuiltinLib::Bit, b"lshift", BuiltinFn::BitLshift),
    (BuiltinLib::Bit, b"rshift", BuiltinFn::BitRshift),
    (BuiltinLib::Table, b"new", BuiltinFn::TblNew),
    (BuiltinLib::Table, b"insert", BuiltinFn::TblInsert),
    (BuiltinLib::Table, b"remove", BuiltinFn::TblRemove),
    (BuiltinLib::Table, b"concat", BuiltinFn::TblConcat),
    (BuiltinLib::String, b"len", BuiltinFn::StrLen),
    (BuiltinLib::String, b"sub", BuiltinFn::StrSub),
    (BuiltinLib::String, b"byte", BuiltinFn::StrByte),
    (BuiltinLib::String, b"char", BuiltinFn::StrChar),
    (BuiltinLib::String, b"rep", BuiltinFn::StrRep),
    (BuiltinLib::String, b"format", BuiltinFn::StrFormat),
    (BuiltinLib::Io, b"write", BuiltinFn::IoWrite),
    (BuiltinLib::Io, b"flush", BuiltinFn::IoFlush),
    (BuiltinLib::IoStdout, b"write", BuiltinFn::IoWrite),
    (BuiltinLib::IoStdout, b"flush", BuiltinFn::IoFlush),
];

pub(crate) fn finalize(mut res: Resolver) -> ProgramHir {
    let mut box_locals = Vec::with_capacity(res.funcs.len());
    for f in &mut res.funcs {
        let mut caps = Vec::with_capacity(f.num_locals);
        for i in 0..f.num_locals {
            caps.push(u8::from(f.local_captured[i] != 0 && f.local_reassigned[i] != 0));
        }
        box_locals.push(caps);
    }
    let funcs = build_funcs(&mut res, &box_locals);
    let mut prog = ProgramHir {
        funcs,
        strings: res.strings,
        num_globals: res.global_names.len(),
        global_names: res.global_names,
        global_mutated: res.global_mutated,
        num_table_sites: res.num_table_sites,
        num_calls: 0,
    };
    crate::resolve_fold::optimize(&mut prog);
    crate::hir::assign_call_ids(&mut prog);
    prog
}

fn build_funcs(res: &mut Resolver, box_locals: &[Vec<u8>]) -> Vec<FuncHir> {
    let mut upval_boxes: Vec<Vec<u8>> = Vec::with_capacity(res.funcs.len());
    let mut funcs = Vec::with_capacity(res.funcs.len());
    for idx in 0..res.funcs.len() {
        let boxes = compute_upval_boxes(&mut res.funcs[idx], box_locals, &upval_boxes);
        let mut body = res.func_bodies[idx].take().unwrap_or(IrBlock { stmts: Vec::new() });
        mark_box_upvals_in_block(&mut body, &boxes);
        let draft = &res.funcs[idx];
        let local_captures = (0..draft.num_locals).map(|i| capture_kind(draft, &box_locals[idx], i)).collect();
        funcs.push(FuncHir {
            id: FuncId(idx as u32),
            parent: draft.parent,
            params: draft.params.clone(),
            num_locals: draft.num_locals,
            local_captures,
            local_reassigned: draft.local_reassigned.clone(),
            upvals: draft.upvals.clone(),
            body,
        });
        upval_boxes.push(boxes);
    }
    funcs
}

fn capture_kind(draft: &crate::resolve::FuncDraft, boxed: &[u8], i: usize) -> CaptureKind {
    if boxed[i] != 0 {
        CaptureKind::MutableBox
    } else if draft.local_captured[i] != 0 {
        CaptureKind::Immutable
    } else {
        CaptureKind::None
    }
}

fn compute_upval_boxes(
    draft: &mut crate::resolve::FuncDraft,
    box_locals: &[Vec<u8>],
    upval_boxes: &[Vec<u8>],
) -> Vec<u8> {
    let Some(parent) = draft.parent else {
        return Vec::new();
    };
    draft
        .upvals
        .iter_mut()
        .map(|cap| {
            let is_box = if !cap.from_parent_upval {
                box_locals[parent][cap.source_index as usize] != 0
            } else {
                upval_boxes[parent][cap.source_index as usize] != 0
            };
            cap.is_box = is_box;
            u8::from(is_box)
        })
        .collect()
}

fn mark_box_upvals_in_block(block: &mut IrBlock, boxes: &[u8]) {
    for stmt in &mut block.stmts {
        mark_box_upvals_in_stmt(stmt, boxes);
    }
}

fn mark_box_upvals_in_stmt(stmt: &mut IrStmt, boxes: &[u8]) {
    match stmt {
        IrStmt::Do(b) => mark_box_upvals_in_block(b, boxes),
        IrStmt::Assign { targets, values } => {
            for lv in targets {
                mark_box_in_lvalue(lv, boxes);
            }
            values.iter_mut().for_each(|e| mark_box_upvals_in_expr(e, boxes));
        }
        IrStmt::Local { values, .. } | IrStmt::Return(values) => {
            values.iter_mut().for_each(|e| mark_box_upvals_in_expr(e, boxes));
        }
        IrStmt::Call(call) => {
            mark_box_upvals_in_expr(&mut call.callee, boxes);
            call.args.iter_mut().for_each(|e| mark_box_upvals_in_expr(e, boxes));
        }
        _ => mark_box_upvals_in_control(stmt, boxes),
    }
}

fn mark_box_in_lvalue(lv: &mut IrLValue, boxes: &[u8]) {
    match lv {
        IrLValue::Upval(u, b) => *b = boxes[u.0 as usize] != 0,
        IrLValue::Field { table, .. } => mark_box_upvals_in_expr(table, boxes),
        IrLValue::Index { table, key } => {
            mark_box_upvals_in_expr(table, boxes);
            mark_box_upvals_in_expr(key, boxes);
        }
        IrLValue::Local(_) | IrLValue::Global(_) => {}
    }
}

fn mark_box_upvals_in_control(stmt: &mut IrStmt, boxes: &[u8]) {
    match stmt {
        IrStmt::If { branches, else_block } => {
            for (c, b) in branches {
                mark_box_upvals_in_expr(c, boxes);
                mark_box_upvals_in_block(b, boxes);
            }
            if let Some(b) = else_block {
                mark_box_upvals_in_block(b, boxes);
            }
        }
        IrStmt::While { cond, body } | IrStmt::Repeat { body, cond } => {
            mark_box_upvals_in_expr(cond, boxes);
            mark_box_upvals_in_block(body, boxes);
        }
        IrStmt::ForNum { start, stop, step, body, .. } => {
            mark_box_upvals_in_expr(start, boxes);
            mark_box_upvals_in_expr(stop, boxes);
            if let Some(s) = step {
                mark_box_upvals_in_expr(s, boxes);
            }
            mark_box_upvals_in_block(body, boxes);
        }
        IrStmt::ForIn { iters, body, .. } => {
            iters.iter_mut().for_each(|e| mark_box_upvals_in_expr(e, boxes));
            mark_box_upvals_in_block(body, boxes);
        }
        _ => {}
    }
}

fn mark_box_upvals_in_expr(expr: &mut IrExpr, boxes: &[u8]) {
    match expr {
        IrExpr::Upval(u, b) => *b = boxes[u.0 as usize] != 0,
        IrExpr::Unary { expr: inner, .. } | IrExpr::Field { table: inner, .. } => {
            mark_box_upvals_in_expr(inner, boxes);
        }
        IrExpr::Binary { left, right, .. } => {
            mark_box_upvals_in_expr(left, boxes);
            mark_box_upvals_in_expr(right, boxes);
        }
        IrExpr::Index { table, key } => {
            mark_box_upvals_in_expr(table, boxes);
            mark_box_upvals_in_expr(key, boxes);
        }
        IrExpr::Table { fields, .. } => mark_box_in_fields(fields, boxes),
        IrExpr::Call(call) => {
            mark_box_upvals_in_expr(&mut call.callee, boxes);
            call.args.iter_mut().for_each(|e| mark_box_upvals_in_expr(e, boxes));
        }
        _ => {}
    }
}

fn mark_box_in_fields(fields: &mut [IrTableField], boxes: &[u8]) {
    for f in fields {
        match f {
            IrTableField::Positional(e) | IrTableField::Named(_, e) => mark_box_upvals_in_expr(e, boxes),
            IrTableField::Indexed(k, v) => {
                mark_box_upvals_in_expr(k, boxes);
                mark_box_upvals_in_expr(v, boxes);
            }
        }
    }
}

pub(crate) fn fold_builtin_global(name: &str) -> Option<IrExpr> {
    if let Some((_, bf)) = BUILTIN_GLOBAL_FNS.iter().find(|(n, _)| *n == name) {
        return Some(IrExpr::BuiltinFn(*bf));
    }
    if let Some((_, lib)) = BUILTIN_GLOBAL_LIBS.iter().find(|(n, _)| *n == name) {
        return Some(IrExpr::BuiltinLib(*lib));
    }
    match name {
        "_VERSION" => Some(IrExpr::Str(VERSION_STR_ID)),
        "arg" => Some(IrExpr::ArgTable),
        _ => None,
    }
}

pub(crate) fn fold_lib_field(lib: BuiltinLib, key: &[u8]) -> Option<IrExpr> {
    if let Some((_, _, bf)) = LIB_FN_FIELDS.iter().find(|(l, k, _)| *l == lib && *k == key) {
        return Some(IrExpr::BuiltinFn(*bf));
    }
    match (lib, key) {
        (BuiltinLib::Math, b"pi") => Some(IrExpr::Float(std::f64::consts::PI)),
        (BuiltinLib::Math, b"huge") => Some(IrExpr::Float(f64::INFINITY)),
        (BuiltinLib::Io, b"stdout") => Some(IrExpr::BuiltinLib(BuiltinLib::IoStdout)),
        _ => None,
    }
}
