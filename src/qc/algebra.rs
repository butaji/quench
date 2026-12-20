//! The category-theory foundations of QuenchCode's Blocks (qc/fold.qc): one recursion scheme
//! (`hylo`, with `fold` and `unfold` its two halves) and the domains it folds into, each an
//! algebra given as data (qc/algebras.qc), read from disk with the op Blocks and the prims' costs
//! (qc/ops/*.qc, the static model's one home) so an edit needs no rebuild.

use std::collections::BTreeSet;
use std::time::Instant;

use crate::root;
use crate::qc::mix::{call, data, load_source};
use crate::qc::{mixrt, primitives};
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
/// The static unfolding of the prim Blocks, run by QuenchCode on a VM of its own: read from disk,
/// so an edit needs no rebuild.
pub const UNFOLD: &str = "qc/unfold-prims.qc";
/// Op Blocks shared by the handler generator and Cranelift.
pub const OPS_DIR: &str = "qc/ops";

/// A file's stamp: its modification time and length. A text read under a stamp is current while the
/// file keeps it, so an edit is seen on the next read and an unchanged file is not read again.
pub type Stamp = (std::time::SystemTime, u64);

/// The stamp of a crate file.
pub fn stamp(path: &str) -> Result<Stamp, String> {
    let meta = std::fs::metadata(root().join(path)).map_err(|e| format!("{path}: {e}"))?;
    Ok((meta.modified().map_err(|e| format!("{path}: {e}"))?, meta.len()))
}

/// Each source read this process, with the stamp it was read under and its text.
type Sources = crate::hash::FastMap<String, (Stamp, std::sync::Arc<str>)>;
static SOURCES: std::sync::OnceLock<std::sync::Mutex<Sources>> = std::sync::OnceLock::new();

/// A QuenchCode source of the crate as it is on disk now: an edit needs no rebuild. A file is read
/// and checked (`purity::check`) again only when its stamp changed.
pub fn source(path: &str) -> Result<String, String> {
    let cache = SOURCES.get_or_init(Default::default);
    let now = stamp(path)?;
    if let Some((_, text)) = cache.lock().expect("the source cache").get(path).filter(|(then, _)| *then == now) {
        return Ok(text.to_string());
    }
    let text = std::fs::read_to_string(root().join(path)).map_err(|e| format!("{path}: {e}"))?;
    crate::qc::purity::check(path, &text)?;
    let text: std::sync::Arc<str> = text.into();
    cache.lock().expect("the source cache").insert(path.to_string(), (now, text.clone()));
    Ok(text.to_string())
}

/// QuenchCode sources of the crate, concatenated in order, as they are on disk now.
pub fn sources(paths: &[&str]) -> Result<String, String> {
    paths.iter().map(|p| source(p)).collect()
}

/// The fields of the op model (`ops-model`), each bound as the global of its name.
const MODEL: [&str; 6] = ["OP-BLOCKS", "OP-NAMES", "DEFBLOCKS", "PRIM-KIND", "PRIM-COST", "BUDGETS"];

/// Loads the algebras, then the op model of the budgets and the op Blocks (with the prims' kinds
/// and costs), into a VM that has the scheme (mix's, or `FOLD`). The model is a value the pure
/// `ops-model` makes; binding its fields as globals is this host's one effect.
pub fn load(vm: &mut Vm) -> Result<(), String> {
    ALGEBRAS.iter().try_for_each(|p| load_source(vm, &source(p)?, p).map(drop))?;
    vm.rooted(|vm, roots| {
        let forms = data(vm, &model_sources()?.concat())?;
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
pub fn handler_sources() -> Result<Vec<Vec<u8>>, String> {
    let dir = std::env::var_os("QX_OPS").map(std::path::PathBuf::from).unwrap_or_else(|| root().join(OPS_DIR));
    let mut ops: Vec<_> = std::fs::read_dir(&dir).map_err(|e| format!("{}: {e}", dir.display()))?.map(|e| e.map(|f| f.path())).collect::<Result<_, _>>().map_err(|e| e.to_string())?;
    ops.retain(|p| p.extension().is_some_and(|x| x == "qc"));
    ops.sort();
    ops.iter().map(|p| std::fs::read(p).map_err(|e| format!("{}: {e}", p.display()))).collect()
}

/// qc/budgets.qc and every op file of `OPS_DIR`, in name order.
fn model_sources() -> Result<Vec<String>, String> {
    let dir = root().join(OPS_DIR);
    let mut entries = std::fs::read_dir(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let mut files: Vec<String> = entries.try_fold(Vec::new(), |mut files, entry| -> Result<_, String> {
        let entry = entry.map_err(|e| format!("{}: {e}", dir.display()))?;
        let name = entry.file_name();
        if !name.as_encoded_bytes().ends_with(b".qc") {
            return Ok(files);
        }
        let name = name
            .into_string()
            .map_err(|name| format!("{}: non-UTF-8 .qc filename {name:?}", dir.display()))?;
        files.push(format!("{OPS_DIR}/{name}"));
        Ok(files)
    })?;
    files.sort();
    std::iter::once(BUDGETS.to_string()).chain(files).map(|f| source(&f)).collect()
}

/// The algebras for a builder, as Rust calls: a VM with the compiler primitives, the scheme, the
/// algebras, the budgets and the op Blocks, all read from disk.
pub struct Algebras {
    pub vm: Vm,
}

impl Algebras {
    pub fn load() -> Result<Algebras, String> {
        let mut vm = Vm::new();
        primitives::register(&mut vm);
        mixrt::register(&mut vm);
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
