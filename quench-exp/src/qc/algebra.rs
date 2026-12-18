//! The category-theory foundations of QuenchCode's Blocks (qc/fold.qc): one recursion scheme
//! (`hylo`, with `fold` and `unfold` its two halves) and the domains it folds into, each an
//! algebra given as data (qc/algebras.qc). The VM contributes the Prim costs the cost algebra
//! sums (`PRIM-COST`, from `vm::ops::PRIMS`, printed from qc/ops/prims.qc), so the static model has one home.

use crate::qc::mix::load_source;
use crate::value::Value;
use crate::vm::Vm;
use crate::vm::ops::PRIMS;

/// The recursion scheme (also part of mix's specializer, `mix::MIX`, so `vm_with_mix` loads it).
pub const FOLD: &str = include_str!("../../qc/fold.qc");
/// The algebras of cell-level Blocks, and the op Blocks of qc/ops/*.qc as their coalgebra.
pub const ALGEBRAS: &str = concat!(
    include_str!("../../qc/algebras.qc"),
    include_str!("../../qc/ops-view.qc"),
    include_str!("../../qc/src-view.qc")
);
/// state = memo { f(events) }: inputs, memos and defstate over the VM's dependency registry.
pub const STATE: &str = include_str!("../../qc/state.qc");
/// The budgets of the cost model and its backpressure (`defbudget` rows).
pub const BUDGETS: &str = include_str!("../../qc/budgets.qc");
/// Where the op Blocks are defined (the `qc_ops!` of vm/ops.rs reads them at build time).
pub const OPS_DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/qc/ops");

/// `PRIM-COST`: each Prim's name to its fast-path cost in Ir.
pub fn register(vm: &mut Vm) {
    let t = vm.table();
    for &(name, cost) in PRIMS {
        let k = vm.string(name.as_bytes());
        vm.set(t, k, Value::int(i64::from(cost))).expect("a string key");
    }
    vm.set_global("PRIM-COST", t);
}

/// Registers `PRIM-COST` and loads the algebras into a VM with mix (`mix::vm_with_mix`).
pub fn load(vm: &mut Vm) -> Result<(), String> {
    register(vm);
    load_source(vm, ALGEBRAS, "algebras").map(drop)
}

/// Loads the budgets table (`BUDGETS`, `budget-limit`).
pub fn load_budgets(vm: &mut Vm) -> Result<(), String> {
    let forms = crate::qc::mix::data(vm, BUDGETS)?;
    crate::qc::mix::call(vm, "load-ops!", &[forms]).map(drop)
}

/// Loads every op Block of `OPS_DIR` (`load-ops!`), so `cost-of` and the other queries read them.
pub fn load_ops(vm: &mut Vm) -> Result<(), String> {
    let mut files: Vec<_> = std::fs::read_dir(OPS_DIR).map_err(|e| e.to_string())?.filter_map(|e| e.ok()).map(|e| e.path()).collect();
    files.sort();
    for f in files {
        let src = std::fs::read_to_string(&f).map_err(|e| e.to_string())?;
        let forms = crate::qc::mix::data(vm, &src)?;
        crate::qc::mix::call(vm, "load-ops!", &[forms])?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod state_tests;
#[cfg(test)]
mod axiom_tests;
