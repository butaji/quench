//! The laws of state = memo { f(events) } (qc/state.qc): replay (M1), transparency (M2),
//! minimality with coalescing (M3) and the O(1) hit (M4).

use super::*;
use crate::qc::mix::{call, shown};
use crate::qc::{mixrt, primitives};

const GEN: &str = include_str!("gen.qc");
const LAWS: &str = include_str!("state-laws.qc");
const CASES: i64 = 2000;
const SEED: i64 = 20_261_218;

/// A VM with the compiler primitives (the VM's own depend!, which mix's prelude would rebind),
/// the recursion scheme, the algebras and state.
fn state_vm() -> Vm {
    let mut vm = Vm::new();
    primitives::register(&mut vm);
    mixrt::register(&mut vm);
    register(&mut vm);
    for (src, name) in [(FOLD, "fold"), (ALGEBRAS, "algebras"), (STATE, "state"), (GEN, "gen"), (LAWS, "laws")] {
        load_source(&mut vm, src, name).unwrap_or_else(|e| panic!("{name}: {e}"));
    }
    load_budgets(&mut vm).unwrap();
    call(&mut vm, "rng-seed!", &[Value::int(SEED)]).unwrap();
    vm
}

fn holds(vm: &mut Vm, law: &str, args: &[Value]) {
    let r = call(vm, law, args).unwrap_or_else(|e| panic!("{law}: {e}"));
    assert!(r.is_nil(), "{}", shown(vm, r));
}

#[test]
fn m1_state_is_the_fold_of_its_log() {
    holds(&mut state_vm(), "law-m1", &[Value::int(CASES)]);
}

#[test]
fn m2_a_memo_is_its_function() {
    holds(&mut state_vm(), "law-m2", &[Value::int(CASES)]);
}

/// One write recomputes exactly the memos that read! the input; three writes before a read! still
/// recompute! each once (coalescing).
#[test]
fn m3_recomputation_is_minimal_and_coalesced() {
    let mut vm = state_vm();
    holds(&mut vm, "law-m3", &[Value::int(CASES), Value::int(1)]);
    holds(&mut vm, "law-m3", &[Value::int(CASES), Value::int(3)]);
}

/// A memo hit specialized by mix is one field load.
#[test]
fn m4_a_hit_is_one_load() {
    let (mut vm, _) = crate::qc::mix::vm_with_mix().unwrap();
    let prog = crate::qc::mix::data(&mut vm, "(define (peek x) (get x \"val\"))").unwrap();
    let entry = vm.string(b"peek");
    let division = crate::qc::mix::list(&mut vm, &[Value::TRUE]);
    let svals = crate::qc::mix::list(&mut vm, &[]);
    let prefix = vm.string(b"hit");
    let r = call(&mut vm, "mix", &[prog, entry, division, svals, prefix]).unwrap();
    assert_eq!(crate::qc::mix::text(&mut vm, r), "(define (hit%1 %1) (get %1 \"val\"))\nhit%1\n");
    assert!(STATE.contains("(define (peek x) (get x \"val\"))"), "the specialized read! is state.qc's");
}

/// A table's shape is state = memo { fold }: the fold of shape transitions over field-add events,
/// shared between objects of one history; a field's slot is a memo dirtied only by its object.
#[test]
fn shape_is_a_memo_of_field_adds() {
    holds(&mut state_vm(), "law-shape", &[]);
}

/// Backpressure: a fact flip-flopping on every write is demoted with exponential backoff, so its
/// memo stops re-specializing (registering) on each write, and stays exact.
#[test]
fn a_flip_flopping_fact_is_demoted() {
    let mut vm = state_vm();
    let r = call(&mut vm, "law-demote", &[Value::int(CASES)]).unwrap();
    assert!(r.is_int(), "{}", shown(&mut vm, r));
    eprintln!("demotion: {} registrations over {CASES} writes", r.as_int());
    assert!(r.as_int() < CASES / 20, "{} registrations", r.as_int());
}
