//! The laws of state = memo { f(events) } (qc/state.qc): replay (M1), transparency (M2),
//! minimality with coalescing (M3) and the O(1) hit (M4).

use super::*;
use crate::qc::mix::{call, shown};
use crate::laws;

laws! {

const LAW_SRC: &str = "src/qc/algebra/state-laws.qc";
const CASES: i64 = 2000;
const SEED: i64 = 20_261_218;

/// The algebras' VM (with the VM's own depend!, which mix's prelude would rebind) and state.
fn state_vm() -> Vm {
    let mut vm = Algebras::load().unwrap().vm;
    for path in [STATE, GEN, LAW_SRC] {
        load_source(&mut vm, &source(path).unwrap(), path).unwrap_or_else(|e| panic!("{path}: {e}"));
    }
    vm
}

fn holds(vm: &mut Vm, law: &str, args: &[Value]) {
    let r = call(vm, law, args).unwrap_or_else(|e| panic!("{law}: {e}"));
    assert!(r.is_nil(), "{}", shown(vm, r));
}

#[law]
fn m1_state_is_the_fold_of_its_log() {
    holds(&mut state_vm(), "law-m1", &[Value::int(CASES), Value::int(SEED)]);
}

#[law]
fn m2_a_memo_is_its_function() {
    holds(&mut state_vm(), "law-m2", &[Value::int(CASES), Value::int(SEED)]);
}

/// One write recomputes exactly the memos that read! the input; three writes before a read! still
/// recompute! each once (coalescing).
#[law]
fn m3_recomputation_is_minimal_and_coalesced() {
    let mut vm = state_vm();
    holds(&mut vm, "law-m3", &[Value::int(CASES), Value::int(1), Value::int(SEED)]);
    holds(&mut vm, "law-m3", &[Value::int(CASES), Value::int(3), Value::int(SEED)]);
}

/// A memo hit specialized by mix is one field load.
#[law]
fn m4_a_hit_is_one_load() {
    let (mut vm, _) = crate::qc::mix::vm_with_mix().unwrap();
    let state = source(STATE).unwrap();
    let peek = state.lines().find(|line| line.starts_with("(define (peek ")).unwrap();
    let prog = data(&mut vm, peek).unwrap();
    let entry = vm.string(b"peek");
    let division = crate::qc::mix::list(&mut vm, &[Value::TRUE]);
    let svals = crate::qc::mix::list(&mut vm, &[]);
    let prefix = vm.string(b"hit");
    let r = call(&mut vm, "mix", &[prog, entry, division, svals, prefix]).unwrap();
    let text = crate::qc::mix::text(&mut vm, r);
    let hit = text.lines().last().unwrap_or_default();
    assert_eq!(text, format!("(define ({hit} %1) (get %1 \"val\"))\n{hit}\n"));
}

/// A table's shape is state = memo { fold }: the fold of shape transitions over field-add events,
/// shared between objects of one history; a field's slot is a memo dirtied only by its object.
#[law]
fn shape_is_a_memo_of_field_adds() {
    holds(&mut state_vm(), "law-shape", &[]);
}

#[law]
fn a_parent_does_not_cache_a_newly_volatile_child() {
    holds(&mut state_vm(), "law-nested-demotion", &[]);
}

/// Backpressure: a fact flip-flopping on every write is demoted with exponential backoff, so its
/// memo stops re-specializing (registering) on each write, and stays exact.
#[law]
fn a_flip_flopping_fact_is_demoted() {
    let mut vm = state_vm();
    let r = call(&mut vm, "law-demote", &[Value::int(CASES)]).unwrap();
    assert!(r.is_int(), "{}", shown(&mut vm, r));
    eprintln!("demotion: {} registrations over {CASES} writes", r.as_int());
    assert!(r.as_int() < CASES / 20, "{} registrations", r.as_int());
}

}
