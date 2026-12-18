//! What each op costs on its fast path, read from the op Blocks themselves (`qc/ops/*.qc`, the one
//! home of an op's meaning) and the `defprim` costs beside them, as they are on disk now: an edit
//! to a Block changes its op's cost with no rebuild. An op costs its dispatch plus the prims of
//! its Block outside `(rt ...)` (the exact fallback), with an `if` counting its test and its
//! then-branch, and `(call BLOCK ...)` the named `defblock`.

use std::collections::HashMap;

use crate::qc::reader::read_all;
use crate::tree::Tree;

use super::session::root;

const OPS_DIR: &str = "qc/ops";
/// The prim that dispatches to the next cell: every op pays it once, whichever ending it has.
const DISPATCH: &str = "goto";
/// Prims that end a chain: counted as the op's one dispatch.
const ENDS: [&str; 3] = [DISPATCH, "enter", "done"];

#[derive(Default)]
pub struct OpCosts {
    prims: HashMap<String, u32>,
    blocks: HashMap<String, Tree>,
    ops: HashMap<String, u32>,
}

fn items(t: &Tree) -> &[Tree] {
    match t {
        Tree::List(v) | Tree::Node(_, _, v) => v,
        _ => &[],
    }
}

fn sym(t: &Tree) -> &str {
    match t {
        Tree::Sym(s) => s,
        _ => "",
    }
}

impl OpCosts {
    /// The costs from `qc/ops/*.qc` under the crate root.
    pub fn load() -> Result<OpCosts, String> {
        let dir = root().join(OPS_DIR);
        let mut files: Vec<_> = std::fs::read_dir(&dir).map_err(|e| format!("{}: {e}", dir.display()))?.filter_map(|e| Some(e.ok()?.path())).collect();
        files.sort();
        let mut forms = Vec::new();
        for f in files.iter().filter(|f| f.extension().is_some_and(|x| x == "qc")) {
            let src = std::fs::read(f).map_err(|e| format!("{}: {e}", f.display()))?;
            forms.extend(read_all(&src).map_err(|e| format!("{}: {e}", f.display()))?);
        }
        let mut costs = OpCosts::default();
        costs.index(&forms);
        costs.price(&forms);
        Ok(costs)
    }

    /// The prim costs and the named blocks.
    fn index(&mut self, forms: &[Tree]) {
        for f in forms.iter().map(items) {
            match (f.first().map_or("", sym), f) {
                ("defprim", [_, name, _, _, Tree::Int(c)]) => _ = self.prims.insert(sym(name).into(), *c as u32),
                ("defblock", [_, head, body]) => _ = self.blocks.insert(sym(&items(head)[0]).into(), body.clone()),
                _ => {}
            }
        }
    }

    /// Each op's cost: `(defop (OP ...) BLOCK)`, or `(defop (FAMILY param...) BLOCK (OP arg...)...)`.
    fn price(&mut self, forms: &[Tree]) {
        let dispatch = self.prims.get(DISPATCH).copied().unwrap_or(0);
        for f in forms.iter().map(items).filter(|f| f.first().map(sym) == Some("defop")) {
            let [_, head, block, rows @ ..] = f else { continue };
            let base = self.cost(block) + dispatch;
            if rows.is_empty() {
                self.ops.insert(sym(&items(head)[0]).into(), base);
            }
            for row in rows.iter().map(items) {
                let args: u32 = row.iter().skip(1).map(|a| self.cost(a)).sum();
                self.ops.insert(sym(&row[0]).into(), base + args);
            }
        }
    }

    fn cost(&self, t: &Tree) -> u32 {
        let v = items(t);
        match v.first().map_or("", sym) {
            "rt" => 0,
            "prim" => {
                let name = sym(&v[1]);
                let own = if ENDS.contains(&name) { 0 } else { self.prims.get(name).copied().unwrap_or(0) };
                own + v[2..].iter().map(|a| self.cost(a)).sum::<u32>()
            }
            "if" => v[1..].iter().take(2).map(|a| self.cost(a)).sum(),
            "call" => self.blocks.get(sym(&v[1])).map_or(0, |b| self.cost(b)) + v[2..].iter().map(|a| self.cost(a)).sum::<u32>(),
            _ => v.iter().map(|a| self.cost(a)).sum(),
        }
    }

    /// The cost of op `name` (0 for an op no Block defines).
    pub fn of(&self, name: &str) -> u32 {
        self.ops.get(name).copied().unwrap_or(0)
    }

    pub fn defines(&self, name: &str) -> bool {
        self.ops.contains_key(name)
    }
}
