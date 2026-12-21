//! The category-theory foundations of QuenchCode's Blocks (qc/fold.qc): one recursion scheme
//! (`hylo`, with `fold` and `unfold` its two halves) and the domains it folds into, each an
//! algebra given as data (qc/algebras.qc), with the op Blocks and the prims' costs (qc/ops/*.qc, the
//! static model's one home). Sources are read from the tree under the crate root (qc/ and src/qc/)
//! and cached for the process: a QuenchCode edit takes effect without rebuilding Rust.

use std::collections::BTreeSet;
use std::time::Instant;

use crate::qc::mix::{call, data, load_source};
use crate::qc::primitives;
use crate::value::Value;
use crate::vm::Vm;

/// The recursion scheme (also part of mix's specializer, `mix::MIX`).
pub const FOLD: &str = "qc/fold.qc";
/// The algebras, the op Blocks' coalgebra (and cost-of, budget) and the source's (L7, L8).
pub const ALGEBRAS: [&str; 3] = ["qc/algebras.qc", "qc/ops-view.qc", "qc/src-view.qc"];
/// state = memo { f(events) }: inputs, memos and defstate over the VM's dependency registry.
pub const STATE: &str = "qc/state.qc";
/// The budgets of the cost model and its backpressure (`defbudget` rows).
pub const BUDGETS: &str = "qc/budgets.qc";
/// The Block generator the algebra and state laws draw their cases from.
pub const GEN: &str = "src/qc/algebra/gen.qc";
/// The static unfolding of the prim Blocks, run by QuenchCode on a VM of its own.
pub const UNFOLD: &str = "qc/unfold-prims.qc";
/// Op Blocks shared by the handler generator and Cranelift.
pub const OPS_DIR: &str = "qc/ops";

/// Reads a QuenchCode source by its path under the crate root. The binary and its laws read the copy
/// compiled in (`source`); the builder (`qx gen`) passes the reader of the tree to the generators.
pub type Reader<'a> = &'a dyn Fn(&str) -> Result<String, String>;

/// A QuenchCode source, read from the tree once and cached for the process.
pub fn built_text(path: &str) -> Result<&'static str, String> {
    use std::collections::HashMap;
    use std::sync::{Mutex, OnceLock};
    static CACHE: OnceLock<Mutex<HashMap<String, &'static str>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(&text) = cache.lock().expect("source cache").get(path) {
        return Ok(text);
    }
    let file = crate::root().join(path);
    let text = std::fs::read_to_string(&file).map_err(|e| format!("{}: {e}", file.display()))?;
    let text: &'static str = Box::leak(text.into_boxed_str());
    cache.lock().expect("source cache").insert(path.to_string(), text);
    Ok(text)
}

/// Every QuenchCode source under qc/ and src/qc/, path-sorted, cached for the process.
pub fn built_files() -> &'static [(&'static str, &'static str)] {
    use std::sync::OnceLock;
    static FILES: OnceLock<Vec<(&'static str, &'static str)>> = OnceLock::new();
    FILES.get_or_init(|| {
        fn walk(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
            for entry in std::fs::read_dir(dir).expect("read qc source directory") {
                let path = entry.expect("read qc source entry").path();
                if path.is_dir() {
                    walk(&path, out);
                } else if path.extension().is_some_and(|x| x == "qc") {
                    out.push(path);
                }
            }
        }
        let mut paths = Vec::new();
        for dir in ["qc", "src/qc"] {
            walk(&crate::root().join(dir), &mut paths);
        }
        let root = crate::root();
        let mut rels: Vec<String> = paths
            .into_iter()
            .map(|p| p.strip_prefix(root).unwrap_or(&p).to_string_lossy().into_owned())
            .collect();
        rels.sort();
        rels.into_iter()
            .map(|rel| {
                let text = built_text(&rel).expect("read qc source");
                (Box::leak(rel.into_boxed_str()) as &'static str, text)
            })
            .collect()
    })
}

/// A QuenchCode source of the crate.
pub fn source(path: &str) -> Result<String, String> {
    built_text(path).map(str::to_string)
}

/// QuenchCode sources of the crate, concatenated in order, as the binary carries them.
pub fn sources(paths: &[&str]) -> Result<String, String> {
    paths.iter().map(|p| source(p)).collect()
}

/// The op files (`OPS_DIR`'s `.qc` files), in name order.
fn op_files() -> Vec<(&'static str, &'static str)> {
    let dir = format!("{OPS_DIR}/");
    built_files().iter().filter(|(p, _)| p.starts_with(dir.as_str()) && p.ends_with(".qc")).copied().collect()
}

/// The fields of the op model (`ops-model`), each bound as the global of its name.
const MODEL: [&str; 6] = ["OP-BLOCKS", "OP-NAMES", "DEFBLOCKS", "PRIM-KIND", "PRIM-COST", "BUDGETS"];

/// Loads the algebras, then the op model of the budgets and the op Blocks (with the prims' kinds
/// and costs), into a VM that has the scheme (mix's, or `FOLD`). The model is a value the pure
/// `ops-model` makes; binding its fields as globals is this host's one effect.
pub fn load(vm: &mut Vm) -> Result<(), String> {
    ALGEBRAS.iter().try_for_each(|p| load_source(vm, &source(p)?, p).map(drop))?;
    vm.rooted(|vm, roots| {
        let forms = data(vm, &model_sources().concat())?;
        let model = call(vm, "ops-model", &[forms])?;
        let model = roots.push(vm, model);
        for field in MODEL {
            let k = vm.string(field.as_bytes());
            let v = vm.get(model, k);
            vm.set_global(field, v);
        }
        Ok(())
    })
}

/// The op Blocks used for handler generation, in the same order for QX and dev runs.
pub fn handler_sources() -> Vec<Vec<u8>> {
    op_files().into_iter().map(|(_, text)| text.as_bytes().to_vec()).collect()
}

/// qc/budgets.qc and every op file of `OPS_DIR`, in name order.
fn model_sources() -> Vec<&'static str> {
    std::iter::once(built_text(BUDGETS).expect("the budgets")).chain(op_files().into_iter().map(|(_, text)| text)).collect()
}

/// The algebras for a builder, as Rust calls: a VM with the compiler primitives, the scheme, the
/// algebras, the budgets and the op Blocks, as the binary carries them.
pub struct Algebras {
    pub vm: Vm,
}

impl Algebras {
    pub fn load() -> Result<Algebras, String> {
        let mut vm = Vm::new();
        primitives::register(&mut vm);
        load_source(&mut vm, &source(FOLD)?, FOLD)?;
        load(&mut vm)?;
        Ok(Algebras { vm })
    }

    /// `(f args...)` of the loaded program, its value as an integer.
    fn int(&mut self, f: &str, args: &[Value]) -> Result<i64, String> {
        let r = call(&mut self.vm, f, args)?;
        if r.is_int() { Ok(r.as_int()) } else { Err(format!("{f}: {}", crate::qc::mix::shown(&mut self.vm, r))) }
    }

    /// Op `name`'s fast-path cost in Ir (its dispatch and its Block's, `cost-of`).
    pub fn op_cost(&mut self, name: &str) -> Result<u32, String> {
        let n = self.vm.string(name.as_bytes());
        self.int("cost-of", &[n]).map(|c| c as u32)
    }

    /// Block `text` (source form, as qc/ops/*.qc writes it) read into the VM's store, as the
    /// algebras take it.
    fn block(&mut self, text: &str) -> Result<Value, String> {
        let forms = crate::qc::reader::read_all(&mut self.vm.blocks, text.as_bytes())?;
        self.vm.adopt_syms();
        let first = self.vm.blocks.list(forms).and_then(|items| items.first().copied()).ok_or("algebra: no Block")?;
        Ok(self.vm.block_value(first))
    }

    /// The fast-path cost of a cell-level Block.
    pub fn block_cost(&mut self, block: &str) -> Result<u32, String> {
        let b = self.block(block)?;
        self.int("block-cost", &[b]).map(|c| c as u32)
    }

    /// What a Block's algebras read beyond the Block itself: the prims it applies and the
    /// defblocks it calls, transitively (its cache key's inputs, with the algebra sources).
    pub fn block_deps(&mut self, block: &str) -> Result<Vec<String>, String> {
        let b = self.block(block)?;
        let r = call(&mut self.vm, "block-deps", &[b])?;
        let mut deps = self.vm.items(r).into_iter().map(|v| crate::qc::mix::shown(&mut self.vm, v)).collect::<Vec<_>>();
        deps.sort();
        Ok(deps)
    }

    /// The ops whose transitive QC Block dependencies intersect `changed`, including any op
    /// named directly.
    pub fn affected_ops(&mut self, changed: &[String]) -> Result<BTreeSet<String>, String> {
        let changed: BTreeSet<&str> = changed.iter().map(String::as_str).collect();
        let names = self.vm.get_global("OP-NAMES");
        let mut affected = BTreeSet::new();
        for name in self.vm.items(names) {
            let op = crate::qc::mix::shown(&mut self.vm, name);
            let key = self.vm.string(op.as_bytes());
            let deps = call(&mut self.vm, "op-deps", &[key])?;
            let hit = changed.contains(op.as_str()) || self.vm.items(deps).into_iter().any(|dep| {
                changed.contains(crate::qc::mix::shown(&mut self.vm, dep).as_str())
            });
            if hit {
                affected.insert(op);
            }
        }
        Ok(affected)
    }

    /// Every op with its cost, and the time it took.
    pub fn op_costs(&mut self) -> Result<(Vec<(String, u32)>, std::time::Duration), String> {
        let t = Instant::now();
        let names = self.vm.get_global("OP-NAMES");
        let mut out = Vec::new();
        for n in self.vm.items(names) {
            let name = crate::qc::mix::shown(&mut self.vm, n);
            let c = self.op_cost(&name)?;
            out.push((name, c));
        }
        Ok((out, t.elapsed()))
    }
}

pub mod axiom_tests;
pub mod state_tests;
pub mod tests;

#[cfg(test)]
mod affected_tests {
    use super::Algebras;

    #[test]
    fn affected_ops_includes_direct_nested_and_primitive_dependencies() {
        let mut algebras = Algebras::load().unwrap();
        assert!(algebras.affected_ops(&["AddI".into()]).unwrap().contains("AddI"));
        assert!(algebras.affected_ops(&["gc-point".into()]).unwrap().contains("NewTable"));
        assert!(algebras.affected_ops(&["goto".into()]).unwrap().contains("Jmp"));
    }
}
