//! What each op costs on its fast path, read from the op Blocks themselves (`qc/ops/*.qc`, the one
//! home of an op's meaning) and the `defprim` costs beside them, as they are on disk now: an edit
//! to a Block changes its op's cost with no rebuild. An op costs its dispatch plus the prims of
//! its Block outside `(rt ...)` (the exact fallback), with an `if` counting its test and its
//! then-branch, and `(call BLOCK ...)` the named `defblock`.

use std::collections::BTreeSet;
use ql::hash::FastMap;

use ql::block::read::Atom;
use ql::block::{Blocks, Ref};
use ql::qc::algebra::OPS_DIR;
use ql::qc::reader::read_all;

use super::session::root;

/// The prim that dispatches to the next cell: every op pays it once, whichever ending it has.
const DISPATCH: &str = "goto";
/// Prims that end a chain: counted as the op's one dispatch.
const ENDS: [&str; 4] = [DISPATCH, "enter", "leave", "done"];
/// The parts of an `(if GUARD THEN ELSE)` a fast path pays: its test and its then-branch.
const IF_PAID: usize = 2;

#[derive(Default)]
pub struct OpCosts {
    /// The ops' sources, read.
    b: Blocks,
    prims: FastMap<String, u32>,
    blocks: FastMap<String, Ref>,
    ops: FastMap<String, u32>,
    /// The prims and blocks each op or block is made of.
    deps: FastMap<String, Vec<String>>,
}

impl OpCosts {
    /// The costs from `qc/ops/*.qc` under the crate root.
    pub fn load() -> Result<OpCosts, String> {
        let dir = root().join(OPS_DIR);
        let mut files: Vec<_> = std::fs::read_dir(&dir).map_err(|e| format!("{}: {e}", dir.display()))?.filter_map(|e| Some(e.ok()?.path())).collect();
        files.sort();
        let mut costs = OpCosts::default();
        let mut forms = Vec::new();
        for f in files.iter().filter(|f| f.extension().is_some_and(|x| x == "qc")) {
            let src = std::fs::read(f).map_err(|e| format!("{}: {e}", f.display()))?;
            let file = read_all(&mut costs.b, &src).map_err(|e| format!("{}: {e}", f.display()))?;
            forms.extend_from_slice(costs.items(file));
        }
        costs.index(&forms);
        costs.price(&forms);
        Ok(costs)
    }

    fn items(&self, r: Ref) -> &[Ref] {
        self.b.list(r).unwrap_or_default()
    }

    fn sym(&self, r: Ref) -> &str {
        self.b.sym(r).unwrap_or_default()
    }

    /// The names a Block uses: the prims it applies and the blocks it calls.
    fn uses(&self, r: Ref) -> Vec<String> {
        let v = self.items(r);
        let own = match self.b.form(r) {
            Some(("prim" | "call", [n, ..])) => Some(self.sym(*n).to_string()),
            _ => None,
        };
        own.into_iter().chain(v.iter().flat_map(|&i| self.uses(i))).collect()
    }

    /// The prim costs and the named blocks.
    fn index(&mut self, forms: &[Ref]) {
        for &f in forms {
            match self.b.form(f) {
                Some(("defprim", &[name, _, _, c, ..])) => {
                    if let Atom::Int(c) = self.b.atom(c) {
                        self.prims.insert(self.sym(name).into(), c as u32);
                    }
                }
                Some(("defblock", &[head, body])) => {
                    let name = self.items(head).first().map_or("", |&h| self.sym(h)).to_string();
                    self.deps.insert(name.clone(), self.uses(body));
                    self.blocks.insert(name, body);
                }
                _ => {}
            }
        }
    }

    /// Each op's cost: `(defop (OP ...) BLOCK)`, or `(defop (FAMILY param...) BLOCK (OP arg...)...)`.
    fn price(&mut self, forms: &[Ref]) {
        let dispatch = self.prims.get(DISPATCH).copied().unwrap_or(0);
        for &f in forms {
            let Some(("defop", &[head, block, ref rows @ ..])) = self.b.form(f) else { continue };
            let base = self.cost(block) + dispatch;
            let used = self.uses(block);
            let mut named: Vec<(String, u32)> = Vec::new();
            if rows.is_empty() {
                named.push((self.items(head).first().map_or("", |&h| self.sym(h)).into(), base));
            }
            for &row in rows {
                let row = self.items(row);
                let args: u32 = row.iter().skip(1).map(|&a| self.cost(a)).sum();
                named.push((row.first().map_or("", |&h| self.sym(h)).into(), base + args));
            }
            for (name, cost) in named {
                self.ops.insert(name.clone(), cost);
                self.deps.insert(name, used.clone());
            }
        }
    }

    fn cost(&self, r: Ref) -> u32 {
        let v = self.items(r);
        let all = |xs: &[Ref]| xs.iter().map(|&a| self.cost(a)).sum::<u32>();
        match self.b.form(r) {
            Some(("rt", _)) => 0,
            Some(("prim", [n, args @ ..])) => {
                let name = self.sym(*n);
                let own = if ENDS.contains(&name) { 0 } else { self.prims.get(name).copied().unwrap_or(0) };
                own + all(args)
            }
            Some(("if", args)) => all(&args[..args.len().min(IF_PAID)]),
            Some(("call", [n, args @ ..])) => self.blocks.get(self.sym(*n)).map_or(0, |&b| self.cost(b)) + all(args),
            _ => all(v),
        }
    }

    /// The cost of op `name` (0 for an op no Block defines).
    pub fn of(&self, name: &str) -> u32 {
        self.ops.get(name).copied().unwrap_or(0)
    }

    /// The ops whose meaning depends on any of `blocks` (op names, `defblock`s or `defprim`s):
    /// those named, and every op or block built on one, transitively.
    pub fn affected_ops(&self, blocks: &[String]) -> BTreeSet<String> {
        let mut hit: BTreeSet<String> = blocks.iter().cloned().collect();
        while let Some(next) = self.deps.iter().find(|(k, d)| !hit.contains(*k) && d.iter().any(|x| hit.contains(x))).map(|(k, _)| k.clone()) {
            hit.insert(next);
        }
        hit.into_iter().filter(|b| self.ops.contains_key(b)).collect()
    }
}
