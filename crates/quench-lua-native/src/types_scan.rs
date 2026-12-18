//! Pre-scan pass on HIR for reachability, packed-array table sites, and method candidates.

use crate::hir::*;
use crate::types::{Analyzer, MethodState};

impl<'a> Analyzer<'a> {
    pub(crate) fn prescan_sites_and_methods(&mut self) {
        if self.prog.global_names.iter().any(|n| n == "getmetatable") {
            self.uses_getmetatable = true;
        }
        self.compute_reachable();
        for fidx in 0..self.prog.funcs.len() {
            if self.func_reachable[fidx] {
                self.scan_block(fidx, &self.prog.funcs[fidx].body);
            }
        }
        for fi in 0..self.prog.funcs.len() {
            self.method_only_key[fi] = match self.closure_uses[fi] {
                crate::types_live::ClosureUse::OnlyKey(k) => Some(k),
                _ => None,
            };
        }
    }

    fn compute_reachable(&mut self) {
        if self.prog.funcs.is_empty() {
            return;
        }
        let mut work = vec![0_usize];
        self.func_reachable[0] = true;
        while let Some(fidx) = work.pop() {
            collect_closures_in_block(&self.prog.funcs[fidx].body, &mut self.func_reachable, &mut work);
        }
    }

    fn scan_block(&mut self, fidx: usize, block: &IrBlock) {
        for s in &block.stmts {
            self.scan_stmt(fidx, s);
        }
    }

    fn scan_stmt(&mut self, fidx: usize, stmt: &IrStmt) {
        match stmt {
            IrStmt::Do(b) => self.scan_block(fidx, b),
            IrStmt::Assign { targets, values } => self.scan_assign(fidx, targets, values),
            IrStmt::Local { values, .. } | IrStmt::Return(values) => {
                values.iter().for_each(|e| self.scan_expr(fidx, e));
            }
            IrStmt::Call(call) => self.scan_call(fidx, call),
            _ => self.scan_stmt_control(fidx, stmt),
        }
    }

    fn scan_stmt_control(&mut self, fidx: usize, stmt: &IrStmt) {
        match stmt {
            IrStmt::If { branches, else_block } => {
                branches.iter().for_each(|(c, b)| {
                    self.scan_expr(fidx, c);
                    self.scan_block(fidx, b);
                });
                if let Some(b) = else_block {
                    self.scan_block(fidx, b);
                }
            }
            IrStmt::While { cond, body } | IrStmt::Repeat { body, cond } => {
                self.scan_expr(fidx, cond);
                self.scan_block(fidx, body);
            }
            IrStmt::ForNum { start, stop, step, body, .. } => {
                self.scan_expr(fidx, start);
                self.scan_expr(fidx, stop);
                if let Some(s) = step {
                    self.scan_expr(fidx, s);
                }
                self.scan_block(fidx, body);
            }
            IrStmt::ForIn { iters, body, .. } => {
                iters.iter().for_each(|e| self.scan_expr(fidx, e));
                self.scan_block(fidx, body);
            }
            _ => {}
        }
    }

    fn scan_assign(&mut self, fidx: usize, targets: &[IrLValue], values: &[IrExpr]) {
        let same_len = targets.len() == values.len();
        for (idx, e) in values.iter().enumerate() {
            if same_len
                && let IrExpr::Closure(fid) = e
                && let Some(IrLValue::Field { key, .. }) = targets.get(idx)
                && Some(*key) != self.index_str_id
            {
                let ci = fid.0 as usize;
                self.closure_uses[ci] = self.closure_uses[ci].join_key(*key);
                continue;
            }
            self.scan_expr(fidx, e);
        }
        for (idx, lv) in targets.iter().enumerate() {
            match lv {
                IrLValue::Local(lid) => self.local_value_escapes[fidx][lid.0 as usize] = true,
                IrLValue::Field { table, key } => {
                    if expr_has_arg_table(table) {
                        self.arg_table_mutated = true;
                    }
                    self.scan_expr(fidx, table);
                    self.record_method_assign(*key, values.get(idx));
                }
                IrLValue::Index { table, key } => {
                    if expr_has_arg_table(table) {
                        self.arg_table_mutated = true;
                    }
                    self.scan_expr(fidx, table);
                    self.scan_expr(fidx, key);
                }
                IrLValue::Upval(..) | IrLValue::Global(_) => {}
            }
        }
    }

    fn record_method_assign(&mut self, key: StrId, rhs: Option<&IrExpr>) {
        let ki = key.0 as usize;
        let cur = &mut self.method_targets[ki];
        match rhs {
            Some(IrExpr::Closure(fid)) => {
                *cur = match *cur {
                    MethodState::Unseen => MethodState::One(*fid),
                    MethodState::One(prev) if prev == *fid => MethodState::One(prev),
                    MethodState::One(_) | MethodState::MultiClosure => MethodState::MultiClosure,
                    MethodState::Impure => MethodState::Impure,
                };
                if *cur != MethodState::Impure && !self.method_candidates[ki].contains(fid) {
                    self.method_candidates[ki].push(*fid);
                }
            }
            _ => {
                *cur = MethodState::Impure;
                self.method_candidates[ki].clear();
            }
        }
    }

    fn scan_call(&mut self, fidx: usize, call: &IrCall) {
        if call.method.is_none() {
            match &*call.callee {
                IrExpr::Field { table, .. } => self.scan_expr(fidx, table),
                IrExpr::Local(_) | IrExpr::Closure(_) => {}
                other => self.scan_expr(fidx, other),
            }
        } else {
            self.scan_expr(fidx, &call.callee);
        }
        call.args.iter().for_each(|e| self.scan_expr(fidx, e));
    }

    fn scan_expr(&mut self, fidx: usize, expr: &IrExpr) {
        match expr {
            IrExpr::BuiltinFn(BuiltinFn::Getmetatable) => self.uses_getmetatable = true,
            IrExpr::ArgTable => self.arg_table_mutated = true,
            IrExpr::Local(lid) => self.local_value_escapes[fidx][lid.0 as usize] = true,
            IrExpr::Field { table, key } => {
                self.field_value_escapes[key.0 as usize] = true;
                self.scan_expr(fidx, table);
            }
            IrExpr::Table { site, fields } => self.scan_table_ctor(fidx, *site, fields),
            IrExpr::Unary { expr: inner, .. } => self.scan_expr(fidx, inner),
            IrExpr::Binary { op: quench_lua::ast::BinOp::And, left, right }
                if matches!(&**left, IrExpr::ArgTable) && is_arg_index_expr(right) =>
            {
                if let IrExpr::Index { key, .. } = &**right {
                    self.scan_expr(fidx, key);
                }
            }
            IrExpr::Index { table, key } if matches!(&**table, IrExpr::ArgTable) => {
                self.scan_expr(fidx, key);
            }
            IrExpr::Binary { left, right, .. } | IrExpr::Index { table: left, key: right } => {
                self.scan_expr(fidx, left);
                self.scan_expr(fidx, right);
            }
            IrExpr::Call(call) => self.scan_call(fidx, call),
            IrExpr::Closure(fid) => {
                self.closure_uses[fid.0 as usize] = crate::types_live::ClosureUse::Escaped;
            }
            _ => {}
        }
    }

    fn scan_table_ctor(&mut self, fidx: usize, site: TableSiteId, fields: &[IrTableField]) {
        if fields.iter().any(|f| !matches!(f, IrTableField::Positional(_))) {
            self.site_eligible[site.0 as usize] = 0;
        }
        for f in fields {
            match f {
                IrTableField::Positional(e) => self.scan_expr(fidx, e),
                IrTableField::Named(k, e) => {
                    if let IrExpr::Closure(fid) = e
                        && Some(*k) != self.index_str_id
                    {
                        let ci = fid.0 as usize;
                        self.closure_uses[ci] = self.closure_uses[ci].join_key(*k);
                    } else {
                        self.scan_expr(fidx, e);
                    }
                    self.record_method_assign(*k, Some(e));
                }
                IrTableField::Indexed(k, v) => {
                    self.site_bad_escape[site.0 as usize] = true;
                    self.site_struct_bad_escape[site.0 as usize] = true;
                    self.scan_expr(fidx, k);
                    self.scan_expr(fidx, v);
                }
            }
        }
    }
}

fn collect_closures_in_block(block: &IrBlock, reachable: &mut [bool], work: &mut Vec<usize>) {
    for stmt in &block.stmts {
        collect_closures_in_stmt(stmt, reachable, work);
    }
}

fn collect_closures_in_stmt(stmt: &IrStmt, reachable: &mut [bool], work: &mut Vec<usize>) {
    match stmt {
        IrStmt::Do(b) => collect_closures_in_block(b, reachable, work),
        IrStmt::Assign { targets, values } => {
            for lv in targets {
                if let IrLValue::Field { table, .. } | IrLValue::Index { table, .. } = lv {
                    collect_closures_in_expr(table, reachable, work);
                }
                if let IrLValue::Index { key, .. } = lv {
                    collect_closures_in_expr(key, reachable, work);
                }
            }
            values.iter().for_each(|e| collect_closures_in_expr(e, reachable, work));
        }
        IrStmt::Local { values, .. } | IrStmt::Return(values) => {
            values.iter().for_each(|e| collect_closures_in_expr(e, reachable, work));
        }
        IrStmt::Call(c) => {
            collect_closures_in_expr(&c.callee, reachable, work);
            c.args.iter().for_each(|e| collect_closures_in_expr(e, reachable, work));
        }
        IrStmt::If { branches, else_block } => {
            branches.iter().for_each(|(c, b)| {
                collect_closures_in_expr(c, reachable, work);
                collect_closures_in_block(b, reachable, work);
            });
            if let Some(eb) = else_block {
                collect_closures_in_block(eb, reachable, work);
            }
        }
        IrStmt::While { cond, body } | IrStmt::Repeat { body, cond } => {
            collect_closures_in_expr(cond, reachable, work);
            collect_closures_in_block(body, reachable, work);
        }
        IrStmt::ForNum { start, stop, step, body, .. } => {
            collect_closures_in_expr(start, reachable, work);
            collect_closures_in_expr(stop, reachable, work);
            if let Some(s) = step {
                collect_closures_in_expr(s, reachable, work);
            }
            collect_closures_in_block(body, reachable, work);
        }
        IrStmt::ForIn { iters, body, .. } => {
            iters.iter().for_each(|e| collect_closures_in_expr(e, reachable, work));
            collect_closures_in_block(body, reachable, work);
        }
        IrStmt::Break => {}
    }
}

fn collect_closures_in_expr(expr: &IrExpr, reachable: &mut [bool], work: &mut Vec<usize>) {
    match expr {
        IrExpr::Closure(fid) => {
            let idx = fid.0 as usize;
            if !reachable[idx] {
                reachable[idx] = true;
                work.push(idx);
            }
        }
        IrExpr::Unary { expr: inner, .. } | IrExpr::Field { table: inner, .. } => {
            collect_closures_in_expr(inner, reachable, work);
        }
        IrExpr::Binary { left, right, .. } | IrExpr::Index { table: left, key: right } => {
            collect_closures_in_expr(left, reachable, work);
            collect_closures_in_expr(right, reachable, work);
        }
        IrExpr::Call(c) => {
            collect_closures_in_expr(&c.callee, reachable, work);
            c.args.iter().for_each(|e| collect_closures_in_expr(e, reachable, work));
        }
        IrExpr::Table { fields, .. } => {
            for f in fields {
                match f {
                    IrTableField::Positional(e) | IrTableField::Named(_, e) => {
                        collect_closures_in_expr(e, reachable, work);
                    }
                    IrTableField::Indexed(k, v) => {
                        collect_closures_in_expr(k, reachable, work);
                        collect_closures_in_expr(v, reachable, work);
                    }
                }
            }
        }
        _ => {}
    }
}

pub(crate) fn is_arg_index_expr(expr: &IrExpr) -> bool {
    match expr {
        IrExpr::Index { table, .. } => matches!(&**table, IrExpr::ArgTable),
        IrExpr::Binary { op: quench_lua::ast::BinOp::And, left, right } => {
            matches!(&**left, IrExpr::ArgTable) && is_arg_index_expr(right)
        }
        _ => false,
    }
}

fn expr_has_arg_table(expr: &IrExpr) -> bool {
    match expr {
        IrExpr::ArgTable => true,
        IrExpr::Unary { expr: inner, .. } | IrExpr::Field { table: inner, .. } => expr_has_arg_table(inner),
        IrExpr::Binary { left, right, .. } | IrExpr::Index { table: left, key: right } => {
            expr_has_arg_table(left) || expr_has_arg_table(right)
        }
        _ => false,
    }
}
