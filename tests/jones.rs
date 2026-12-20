//! Typed Jones optimality of the default tier: the regions printed for AWFY's hot functions keep
//! no interpretive residue beyond what the program's own code does (`ql::clif::region::Census`:
//! compares of tags, nil and shapes, stores of registers to the frame, and representation moves on
//! words of a proven kind: a proven Float kept as a word, a proven Int's payload taken out or its tag
//! put back). The count only shrinks:
//! `RESIDUE` is the most it may be, lowered with each change that removes some, down to 0.

use ql::Vm;
use ql::clif::region::census;

/// The most residue the AWFY regions may keep, in total.
const RESIDUE: usize = 10_582;

const BENCHES: &[&str] = &[
    "bounce", "cd", "deltablue", "havlak", "json", "list", "mandelbrot", "nbody", "permute", "queens", "richards", "sieve", "storage", "towers",
];

#[test]
fn awfy_regions_keep_no_interpretive_residue() {
    assert!(ql::vm::clif::tier_native(), "regions need the interpreter's handlers (x86-64)");
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/bench/awfy");
    // The benchmarks run side by side, one VM each: the census is the sum over all of them, and
    // every region is made from the function's own entries, so the total is the same as in turn.
    let rows = ql::parallel::map(BENCHES, |b| {
        let t = std::time::Instant::now();
        let mut vm = Vm::new();
        ql::lua::load::install(&mut vm).expect("the Lua compiler");
        let script = format!("{dir}/{b}.lua");
        ql::lua::load::run_script(&mut vm, &[script.as_str(), "1"]).expect("the benchmark runs");
        std::mem::forget(vm);
        format!("{b:<11} {:>9.3?}", t.elapsed())
    });
    ql::vm::clif::settle();
    let all = census();
    eprintln!("{}\nall: {all:?} total {}", rows.join("\n"), all.total());
    assert!(all.total() <= RESIDUE, "the regions keep {} checks and stores, more than {RESIDUE}", all.total());
}
