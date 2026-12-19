//! Typed Jones optimality of the default tier: the regions printed for AWFY's hot functions keep
//! no interpretive residue beyond what the program's own code does (`ql::clif::region::Census`:
//! compares of tags, nil and shapes, stores of registers to the frame, and representation moves on
//! words of a proven kind: a proven Float kept as a word, a proven Int's payload taken out or its tag
//! put back). The count only shrinks:
//! `RESIDUE` is the most it may be, lowered with each change that removes some, down to 0.

use ql::Vm;
use ql::clif::region::{Census, census};

/// The most residue the AWFY regions may keep, in total.
const RESIDUE: usize = 33_399;

const BENCHES: &[&str] = &[
    "bounce", "cd", "deltablue", "havlak", "json", "list", "mandelbrot", "nbody", "permute", "queens", "richards", "sieve", "storage", "towers",
];

#[test]
fn awfy_regions_keep_no_interpretive_residue() {
    assert!(ql::vm::clif::tier_native(), "regions need the interpreter's handlers (x86-64)");
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/bench/awfy");
    let mut before = Census::default();
    let mut rows = Vec::new();
    for b in BENCHES {
        let mut vm = Vm::new();
        ql::lua::load::install(&mut vm).expect("the Lua compiler");
        let script = format!("{dir}/{b}.lua");
        ql::lua::load::run_script(&mut vm, &[script.as_str(), "1"]).expect("the benchmark runs");
        ql::vm::clif::settle();
        let now = census();
        let d = now - before;
        rows.push(format!("{b:<11} tag {:>6} nil {:>6} shape {:>6} store {:>6} rep {:>6} total {:>7} | edge {:>6}", d.tag, d.nil, d.shape, d.store, d.rep, d.total(), d.edge));
        before = now;
        std::mem::forget(vm);
    }
    let all = census();
    eprintln!("{}\nall: {all:?} total {}", rows.join("\n"), all.total());
    assert!(all.total() <= RESIDUE, "the regions keep {} checks and stores, more than {RESIDUE}", all.total());
}
