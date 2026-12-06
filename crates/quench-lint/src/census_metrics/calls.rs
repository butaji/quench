//! Metrics that count calls: guest re-entries, wall-clock and mode reads, stable-fact epoch reads.

use syn::visit::Visit;

use crate::shape::is_test;

const GUEST_REENTRY: &str = "call_value";
const WALL_CLOCK: [&str; 2] = ["Instant", "now"];
const MODE_READERS: [&[&str]; 2] = [&["JitMode", "process"], &["tiers_allowed"]];
const EXECUTION_MODE: &str = "ExecutionMode";
const STABLE_EPOCH_READS: [&str; 1] = ["prototype_layout_epoch"];

/// Calls that match a predicate, outside test modules.
struct Calls<F>(F, usize);

impl<'ast, F: FnMut(&'ast syn::Expr) -> bool> Visit<'ast> for Calls<F> {
    fn visit_expr(&mut self, expr: &'ast syn::Expr) {
        self.1 += usize::from((self.0)(expr));
        syn::visit::visit_expr(self, expr);
    }

    fn visit_item_mod(&mut self, module: &'ast syn::ItemMod) {
        if !is_test(&module.attrs) {
            syn::visit::visit_item_mod(self, module);
        }
    }
}

fn count_calls<'ast>(file: &'ast syn::File, matches: impl FnMut(&'ast syn::Expr) -> bool) -> usize {
    let mut calls = Calls(matches, 0);
    calls.visit_file(file);
    calls.1
}

/// `.call_value(..)` calls: Rust re-entering guest code through a nested run instead of
/// returning a continuation to the lane (P2).
pub fn guest_reentries(file: &syn::File) -> usize {
    count_calls(
        file,
        |expr| matches!(expr, syn::Expr::MethodCall(call) if call.method == GUEST_REENTRY),
    )
}

/// `Instant::now()` calls: policy read from wall time instead of the work clock (P7).
pub fn wall_clock_reads(file: &syn::File) -> usize {
    count_calls(file, |expr| {
        matches!(expr, syn::Expr::Call(call) if matches!(&*call.func, syn::Expr::Path(callee)
            if callee.path.segments.iter().rev().take(WALL_CLOCK.len()).map(|segment| segment.ident.to_string())
                .eq(WALL_CLOCK.iter().rev().map(|name| name.to_string()))))
    })
}

/// Reads of the mode a process runs in: a call of a mode reader (`MODE_READERS`) or a comparison with an
/// `ExecutionMode` variant. Outside the tier policy each is a mode gate, which plan rule 3 (TOD-2456) forbids:
/// a fact holds in every tier or in none.
pub fn mode_reads(file: &syn::File) -> usize {
    count_calls(file, |expr| match expr {
        syn::Expr::Call(call) => {
            matches!(&*call.func, syn::Expr::Path(callee) if MODE_READERS.iter().any(|reader| ends_with(&callee.path, reader)))
        }
        syn::Expr::Binary(binary) if crate::is_equality(&binary.op) => {
            [&*binary.left, &*binary.right]
                .into_iter()
                .any(names_execution_mode)
        }
        _ => false,
    })
}

fn ends_with(path: &syn::Path, tail: &[&str]) -> bool {
    path.segments.len() >= tail.len()
        && path
            .segments
            .iter()
            .rev()
            .zip(tail.iter().rev())
            .all(|(segment, name)| segment.ident == name)
}

fn names_execution_mode(expr: &syn::Expr) -> bool {
    matches!(expr, syn::Expr::Path(path) if path.path.segments.iter().any(|segment| segment.ident == EXECUTION_MODE))
}

/// Reads of a stable-fact epoch: a per-use re-check that a code dependency replaces (P1).
pub fn stable_epoch_reads(file: &syn::File) -> usize {
    count_calls(file, |expr| match expr {
        syn::Expr::MethodCall(call) => STABLE_EPOCH_READS.iter().any(|name| call.method == *name),
        syn::Expr::Call(call) => match &*call.func {
            syn::Expr::Path(callee) => {
                let last = callee.path.segments.last();
                last.is_some_and(|last| STABLE_EPOCH_READS.iter().any(|name| last.ident == *name))
            }
            _ => false,
        },
        _ => false,
    })
}
