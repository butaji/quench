//! The category-theory foundations of QuenchCode's Blocks (qc/fold.qc): one recursion scheme
//! (`hylo`, with `fold` and `unfold` its two halves) and the domains it folds into, each an
//! algebra given as data (qc/algebras.qc). The VM contributes the Prim costs the cost algebra
//! sums (`PRIM-COST`, from `vm::prim::PRIMS`), so the static model has one home.

use crate::qc::mix::load_source;
use crate::value::Value;
use crate::vm::Vm;
use crate::vm::prim::PRIMS;

/// The recursion scheme and the algebras, in load order.
pub const ALGEBRA: [&str; 2] = [include_str!("../../qc/fold.qc"), include_str!("../../qc/algebras.qc")];

/// `PRIM-COST`: each Prim's name to its fast-path cost in Ir.
pub fn register(vm: &mut Vm) {
    let t = vm.table();
    for &(name, cost) in PRIMS {
        let k = vm.string(name.as_bytes());
        vm.set(t, k, Value::int(i64::from(cost))).expect("a string key");
    }
    vm.set_global("PRIM-COST", t);
}

/// Registers `PRIM-COST` and loads the scheme and the algebras.
pub fn load(vm: &mut Vm) -> Result<(), String> {
    register(vm);
    load_source(vm, &ALGEBRA.concat(), "algebra").map(drop)
}

#[cfg(test)]
mod tests;
