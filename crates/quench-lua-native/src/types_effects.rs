//! Post-fixpoint HIR analyses: closure escape/materialization, multi-return calls, and allocation effects.

use quench_lua::ast::BinOp;

use crate::hir::*;
use crate::types::{Analyzer, MethodState};
use crate::types_lattice::ValType;

impl<'a> Analyzer<'a> {
    pub(crate) fn compute_post_fixpoint_facts(&mut self) {
        self.compute_closure_escapes();
        self.compute_called_multi_ret();
        self.compute_may_alloc();
    }

    fn compute_closure_escapes(&mut self) {
        if !self.func_escapes.is_empty() {
            self.func_escapes[0] = true;
        }
        for fidx in 0..self.prog.funcs.len() {
            if self.func_reachable[fidx] && !self.prog.funcs[fidx].upvals.is_empty() {
                self.func_needs_closure[fidx] = true;
            }
            if self.func_reachable[fidx] {
                self.mark_escapes_block(fidx, &self.prog.funcs[fidx].body);
            }
        }
    }

    fn mark_escapes_block(&mut self, fidx: usize, block: &IrBlock) {
        for s in &block.stmts {
            self.mark_escapes_stmt(fidx, s);
        }
    }

    fn mark_escapes_stmt(&mut self, fidx: usize, stmt: &IrStmt) {
        match stmt {
            IrStmt::Do(b) => self.mark_escapes_block(fidx, b),
            IrStmt::Assign { targets, values } => self.mark_escapes_assign(targets, values),
            IrStmt::Local { locals, values } => self.mark_escapes_local(fidx, locals, values),
            IrStmt::Call(call) => self.mark_escapes_call(call),
            IrStmt::Return(vals) => vals.iter().for_each(|e| self.mark_escapes_expr(e)),
            IrStmt::If { branches, else_block } => {
                branches.iter().for_each(|(c, b)| {
                    self.mark_escapes_expr(c);
                    self.mark_escapes_block(fidx, b);
                });
                if let Some(eb) = else_block {
                    self.mark_escapes_block(fidx, eb);
                }
            }
            IrStmt::While { cond, body } | IrStmt::Repeat { body, cond } => {
                self.mark_escapes_expr(cond);
                self.mark_escapes_block(fidx, body);
            }
            IrStmt::ForNum { start, stop, step, body, .. } => {
                self.mark_escapes_expr(start);
                self.mark_escapes_expr(stop);
                if let Some(s) = step {
                    self.mark_escapes_expr(s);
                }
                self.mark_escapes_block(fidx, body);
            }
            IrStmt::ForIn { iters, body, .. } => {
                iters.iter().for_each(|e| self.mark_escapes_expr(e));
                self.mark_escapes_block(fidx, body);
            }
            IrStmt::Break => {}
        }
    }

    fn mark_escapes_local(&mut self, fidx: usize, locals: &[LocalId], values: &[IrExpr]) {
        for (i, e) in values.iter().enumerate() {
            if let IrExpr::Closure(fid) = e
                && let Some(lid) = locals.get(i)
                && self.can_elide_local_closure(fidx, *lid, *fid)
            {
                continue;
            }
            self.mark_escapes_expr(e);
        }
    }

    fn can_elide_local_closure(&self, fidx: usize, lid: LocalId, fid: FuncId) -> bool {
        let f = &self.prog.funcs[fidx];
        let li = lid.0 as usize;
        !self.local_value_escapes[fidx][li]
            && f.local_reassigned[li] == 0
            && f.local_captures[li] == CaptureKind::None
            && self.prog.funcs[fid.0 as usize].upvals.is_empty()
    }

    fn mark_escapes_assign(&mut self, targets: &[IrLValue], values: &[IrExpr]) {
        let mut method_key_ok = vec![false; values.len()];
        for (i, lv) in targets.iter().enumerate() {
            match lv {
                IrLValue::Field { table, key } => {
                    self.mark_escapes_expr(table);
                    if let Some(IrExpr::Closure(fid)) = values.get(i)
                        && self.method_field_tracks_calls(*key)
                    {
                        self.func_needs_closure[fid.0 as usize] = true;
                        method_key_ok[i] = true;
                    }
                }
                IrLValue::Index { table, key } => {
                    self.mark_escapes_expr(table);
                    self.mark_escapes_expr(key);
                }
                _ => {}
            }
        }
        for (i, v) in values.iter().enumerate() {
            if !method_key_ok[i] {
                self.mark_escapes_expr(v);
            }
        }
    }

    fn method_field_tracks_calls(&self, key: StrId) -> bool {
        let ki = key.0 as usize;
        self.methods_sound()
            && self.method_reads_sound()
            && !matches!(self.method_targets[ki], MethodState::Unseen | MethodState::Impure)
            && !self.field_value_escapes[ki]
            && Some(key) != self.index_str_id
    }

    fn mark_escapes_call(&mut self, call: &IrCall) {
        if !(call.method.is_none() && matches!(&*call.callee, IrExpr::Closure(_))) {
            self.mark_escapes_expr(&call.callee);
        }
        call.args.iter().for_each(|e| self.mark_escapes_expr(e));
    }

    fn mark_escapes_expr(&mut self, expr: &IrExpr) {
        match expr {
            IrExpr::Closure(fid) => {
                self.func_escapes[fid.0 as usize] = true;
                self.func_needs_closure[fid.0 as usize] = true;
            }
            IrExpr::Unary { expr: inner, .. } | IrExpr::Field { table: inner, .. } => self.mark_escapes_expr(inner),
            IrExpr::Binary { left, right, .. } | IrExpr::Index { table: left, key: right } => {
                self.mark_escapes_expr(left);
                self.mark_escapes_expr(right);
            }
            IrExpr::Call(call) => self.mark_escapes_call(call),
            IrExpr::Table { fields, .. } => {
                for f in fields {
                    match f {
                        IrTableField::Positional(e) => self.mark_escapes_expr(e),
                        IrTableField::Named(k, IrExpr::Closure(fid)) if self.method_field_tracks_calls(*k) => {
                            self.func_needs_closure[fid.0 as usize] = true;
                        }
                        IrTableField::Named(_, e) => self.mark_escapes_expr(e),
                        IrTableField::Indexed(k, v) => {
                            self.mark_escapes_expr(k);
                            self.mark_escapes_expr(v);
                        }
                    }
                }
            }
            _ => {}
        }
    }

    fn compute_called_multi_ret(&mut self) {
        let mut changed = true;
        while changed {
            changed = false;
            for fidx in 0..self.prog.funcs.len() {
                if self.func_reachable[fidx] {
                    changed |= self.mark_multi_ret_block(fidx, &self.prog.funcs[fidx].body);
                }
            }
        }
    }

    fn mark_multi_ret_block(&mut self, fidx: usize, block: &IrBlock) -> bool {
        let mut changed = false;
        for s in &block.stmts {
            match s {
                IrStmt::Do(b) => changed |= self.mark_multi_ret_block(fidx, b),
                IrStmt::Local { locals, values } if locals.len() > 1 && values.len() == 1 => {
                    if let IrExpr::Call(c) = &values[0] {
                        changed |= self.mark_call_targets_multi_ret(fidx, c);
                    }
                }
                IrStmt::Assign { targets, values } if targets.len() > 1 && values.len() == 1 => {
                    if let IrExpr::Call(c) = &values[0] {
                        changed |= self.mark_call_targets_multi_ret(fidx, c);
                    }
                }
                IrStmt::ForIn { iters, body, .. } => {
                    if iters.len() == 1 && let IrExpr::Call(c) = &iters[0] {
                        changed |= self.mark_call_targets_multi_ret(fidx, c);
                    }
                    changed |= self.mark_multi_ret_block(fidx, body);
                }
                IrStmt::Return(vals) if vals.len() == 1 && self.func_called_multi_ret[fidx] => {
                    if let IrExpr::Call(c) = &vals[0] {
                        changed |= self.mark_call_targets_multi_ret(fidx, c);
                    }
                }
                IrStmt::If { branches, else_block } => {
                    for (_, b) in branches {
                        changed |= self.mark_multi_ret_block(fidx, b);
                    }
                    if let Some(eb) = else_block {
                        changed |= self.mark_multi_ret_block(fidx, eb);
                    }
                }
                IrStmt::While { body, .. } | IrStmt::Repeat { body, .. } | IrStmt::ForNum { body, .. } => {
                    changed |= self.mark_multi_ret_block(fidx, body);
                }
                _ => {}
            }
        }
        changed
    }

    fn mark_call_targets_multi_ret(&mut self, fidx: usize, call: &IrCall) -> bool {
        let mut changed = false;
        if let Some(fids) = self.static_call_targets(fidx, call) {
            for fid in fids {
                if !self.func_called_multi_ret[fid.0 as usize] {
                    self.func_called_multi_ret[fid.0 as usize] = true;
                    changed = true;
                }
            }
        }
        changed
    }

    fn compute_may_alloc(&mut self) {
        for fidx in 0..self.prog.funcs.len() {
            if !self.func_reachable[fidx] {
                continue;
            }
            let f = &self.prog.funcs[fidx];
            if f.local_captures.iter().any(|c| *c == CaptureKind::MutableBox)
                || self.block_has_local_alloc(fidx, &f.body)
            {
                self.func_may_alloc[fidx] = true;
            }
        }
        let mut changed = true;
        while changed {
            changed = false;
            for fidx in 0..self.prog.funcs.len() {
                if self.func_reachable[fidx] && !self.func_may_alloc[fidx] {
                    if self.block_calls_alloc(fidx, &self.prog.funcs[fidx].body) {
                        self.func_may_alloc[fidx] = true;
                        changed = true;
                    }
                }
            }
        }
    }

    fn block_has_local_alloc(&self, fidx: usize, block: &IrBlock) -> bool {
        block.stmts.iter().any(|s| self.stmt_has_local_alloc(fidx, s))
    }

    fn stmt_has_local_alloc(&self, fidx: usize, stmt: &IrStmt) -> bool {
        match stmt {
            IrStmt::Do(b) => self.block_has_local_alloc(fidx, b),
            IrStmt::Assign { targets, values } => {
                self.assign_has_local_alloc(fidx, targets)
                    || values.iter().any(|e| self.expr_has_local_alloc(fidx, e))
            }
            IrStmt::Local { values, .. } | IrStmt::Return(values) => {
                values.iter().any(|e| self.expr_has_local_alloc(fidx, e))
            }
            IrStmt::Call(c) => self.call_has_local_alloc(fidx, c),
            IrStmt::If { branches, else_block } => {
                branches.iter().any(|(c, b)| self.expr_has_local_alloc(fidx, c) || self.block_has_local_alloc(fidx, b))
                    || else_block.as_ref().is_some_and(|b| self.block_has_local_alloc(fidx, b))
            }
            IrStmt::While { cond, body } | IrStmt::Repeat { body, cond } => {
                self.expr_has_local_alloc(fidx, cond) || self.block_has_local_alloc(fidx, body)
            }
            IrStmt::ForNum { start, stop, step, body, .. } => {
                self.expr_has_local_alloc(fidx, start)
                    || self.expr_has_local_alloc(fidx, stop)
                    || step.as_ref().is_some_and(|s| self.expr_has_local_alloc(fidx, s))
                    || self.block_has_local_alloc(fidx, body)
            }
            IrStmt::ForIn { .. } => true,
            IrStmt::Break => false,
        }
    }

    fn assign_has_local_alloc(&self, fidx: usize, targets: &[IrLValue]) -> bool {
        targets.iter().any(|lv| match lv {
            IrLValue::Index { .. } => true,
            IrLValue::Field { table, key } => {
                if self.expr_has_local_alloc(fidx, table) {
                    return true;
                }
                let (ty, _) = self.peek_expr_type_sites(fidx, table);
                let direct_struct = matches!(
                    ty,
                    ValType::Struct(sid, _) if self.find_struct_field(sid, *key).is_some()
                );
                let direct_sized = matches!(ty, ValType::SizedArr(sk, false, _) if sk == *key);
                !(direct_struct || direct_sized)
            }
            _ => false,
        })
    }

    fn expr_has_local_alloc(&self, fidx: usize, expr: &IrExpr) -> bool {
        match expr {
            IrExpr::Table { .. } | IrExpr::BuiltinLib(_) => true,
            IrExpr::Closure(fid) => !self.prog.funcs[fid.0 as usize].upvals.is_empty(),
            IrExpr::Binary { op: BinOp::Concat, .. } => true,
            IrExpr::Field { .. } | IrExpr::Index { .. } if self.has_fn_index_metamethod => true,
            IrExpr::Field { table, .. } | IrExpr::Unary { expr: table, .. } => self.expr_has_local_alloc(fidx, table),
            IrExpr::Binary { left, right, .. } | IrExpr::Index { table: left, key: right } => {
                self.expr_has_local_alloc(fidx, left) || self.expr_has_local_alloc(fidx, right)
            }
            IrExpr::Call(c) => self.call_has_local_alloc(fidx, c),
            _ => false,
        }
    }

    fn call_has_local_alloc(&self, fidx: usize, call: &IrCall) -> bool {
        if self.expr_has_local_alloc(fidx, &call.callee)
            || call.args.iter().any(|a| self.expr_has_local_alloc(fidx, a))
        {
            return true;
        }
        if self.has_fn_index_metamethod && call.method.is_some() {
            return true;
        }
        if call.method.is_none() {
            if let IrExpr::BuiltinFn(bf) = *call.callee {
                return !is_non_alloc_builtin(bf);
            }
            if let (ValType::Builtin(bf), _) = self.peek_expr_type_sites(fidx, &call.callee)
                && is_non_alloc_builtin(bf)
            {
                return false;
            }
        }
        self.static_call_targets(fidx, call).is_none()
    }

    fn block_calls_alloc(&self, fidx: usize, block: &IrBlock) -> bool {
        block.stmts.iter().any(|s| match s {
            IrStmt::Do(b) | IrStmt::While { body: b, .. } | IrStmt::Repeat { body: b, .. } | IrStmt::ForNum { body: b, .. } | IrStmt::ForIn { body: b, .. } => {
                let has_expr = match s {
                    IrStmt::While { cond, .. } | IrStmt::Repeat { cond, .. } => self.expr_calls_alloc(fidx, cond),
                    IrStmt::ForNum { start, stop, step, .. } => {
                        self.expr_calls_alloc(fidx, start)
                            || self.expr_calls_alloc(fidx, stop)
                            || step.as_ref().is_some_and(|e| self.expr_calls_alloc(fidx, e))
                    }
                    IrStmt::ForIn { iters, .. } => iters.iter().any(|e| self.expr_calls_alloc(fidx, e)),
                    _ => false,
                };
                has_expr || self.block_calls_alloc(fidx, b)
            }
            IrStmt::Assign { values, .. } | IrStmt::Local { values, .. } | IrStmt::Return(values) => {
                values.iter().any(|e| self.expr_calls_alloc(fidx, e))
            }
            IrStmt::Call(c) => self.call_targets_alloc(fidx, c),
            IrStmt::If { branches, else_block } => {
                branches.iter().any(|(c, b)| self.expr_calls_alloc(fidx, c) || self.block_calls_alloc(fidx, b))
                    || else_block.as_ref().is_some_and(|b| self.block_calls_alloc(fidx, b))
            }
            IrStmt::Break => false,
        })
    }

    fn expr_calls_alloc(&self, fidx: usize, expr: &IrExpr) -> bool {
        match expr {
            IrExpr::Call(c) => self.call_targets_alloc(fidx, c),
            IrExpr::Unary { expr: inner, .. } | IrExpr::Field { table: inner, .. } => self.expr_calls_alloc(fidx, inner),
            IrExpr::Binary { left, right, .. } | IrExpr::Index { table: left, key: right } => {
                self.expr_calls_alloc(fidx, left) || self.expr_calls_alloc(fidx, right)
            }
            _ => false,
        }
    }

    fn call_targets_alloc(&self, fidx: usize, call: &IrCall) -> bool {
        if self.expr_calls_alloc(fidx, &call.callee)
            || call.args.iter().any(|e| self.expr_calls_alloc(fidx, e))
        {
            return true;
        }
        let Some(fids) = self.static_call_targets(fidx, call) else {
            if call.method.is_none() {
                if let IrExpr::BuiltinFn(bf) = *call.callee {
                    return !is_non_alloc_builtin(bf);
                }
                if let (ValType::Builtin(bf), _) = self.peek_expr_type_sites(fidx, &call.callee)
                    && is_non_alloc_builtin(bf)
                {
                    return false;
                }
            }
            return true;
        };
        fids.iter().any(|fid| self.func_may_alloc[fid.0 as usize])
    }
}

fn is_non_alloc_builtin(bf: BuiltinFn) -> bool {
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
