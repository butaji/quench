//! Programs the differential fuzzer (`quench-fuzz`) reduced from a tier disagreement: every shipped mode must
//! print what the interpreter prints and exit as it does.
use std::{path::Path, process::Command};

/// The modes Quench ships: the interpreter, the b-jit alone, and the default tiers.
const MODES: [&[&str]; 3] = [&["--no-jit"], &["--b-jit"], &[]];
const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/tiers");

/// The exit status and standard output of `quench` running `program` under `mode`.
fn run(mode: &[&str], program: &Path) -> (Option<i32>, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_quench"))
        .args(mode)
        .arg(program)
        .env_remove("NODE_OPTIONS")
        .output()
        .expect("run quench");
    (
        output.status.code(),
        String::from_utf8_lossy(&output.stdout).into_owned(),
    )
}

fn agrees(name: &str) {
    let program = Path::new(FIXTURES).join(name);
    let reference = run(MODES[0], &program);
    for mode in &MODES[1..] {
        assert_eq!(run(mode, &program), reference, "{name} under {mode:?}");
    }
}

/// A loop region's direct call pushes its callee's native frame, whose own entry contract then fails: the run's
/// `Entry` leave is a leave inside that frame, which the lane resumes, not an entry the region never made
/// (TOD-2605, fuzzer seeds 70 and 83).
#[test]
fn a_callee_entry_leave_inside_a_loop_region_resumes_in_the_callee() {
    agrees("region_callee_entry_leave.js");
}

#[test]
fn a_step_that_leaves_carries_its_result_as_the_accumulator() {
    agrees("step_leave_carries_accumulator.js");
}

#[test]
fn a_relation_with_a_non_number_constant_converts_it() {
    agrees("relation_with_non_number_constant.js");
}
