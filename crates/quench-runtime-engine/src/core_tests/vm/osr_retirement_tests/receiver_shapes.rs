//! OSR retirement tests: receiver shapes.

use super::*;

#[test]
#[cfg(not(quench_profiled))]
fn shared_osr_receiver_shape_departures_between_runs_do_not_exhaust_compilations() {
    quench_runtime::vm::tier_policy::force_admission();
    let program = Engine::compile(quench_runtime::ExecutionRequest::script(
        SOURCE,
        "osr-receiver-shape-departure.js",
    ))
    .unwrap();
    let function_id = program.function_named("sum").unwrap();
    let mut vm = test_vm();
    vm.execute(&program).unwrap();
    let (sum, anchor, list) = sum_and_objects(&mut vm);
    let mut shape = vm.heap.object(anchor).unwrap().exact_shape();
    for round in 0..40_i32 {
        let iterations = if round == 0 { 1005.0 } else { 1.0 };
        assert_eq!(
            vm.call_value(
                &program,
                sum,
                Value::UNDEFINED,
                &[list, Value::number(iterations)]
            )
            .unwrap(),
            Value::number(iterations)
        );
        shape = depart(&mut vm, anchor, shape, round);
    }
    let site = osr_site(&vm, function_id);
    assert!(
        site.runs > 0,
        "the guarded field loop must publish and run natively: {site:?}"
    );
}

/// The b-jit's site rows read the interpreter's live cache, so a shape change is a miss the interpreter's run of
/// the access refreshes: the region is native again from the next entry, without a patch.
#[test]
#[cfg(not(quench_profiled))]
fn bjit_loop_whose_receiver_shape_changes_once_runs_native_again_after_one_leave() {
    // The base tier's stencil rows are x86-64's.
    if !cfg!(target_arch = "x86_64") {
        return;
    }
    quench_runtime::vm::tier_policy::force_admission();
    let runs = repatch_leaves(1)[0];
    assert!(
        runs >= 2,
        "the region runs again after the leave: {runs} runs"
    );
}

/// However often the receiver's shape changes, each change costs at most one leave and the loop runs native after it.
#[test]
#[cfg(not(quench_profiled))]
fn bjit_site_whose_receiver_shape_changes_repeatedly_stays_native() {
    // The base tier's stencil rows are x86-64's.
    if !cfg!(target_arch = "x86_64") {
        return;
    }
    quench_runtime::vm::tier_policy::force_admission();
    let leaves = repatch_leaves(8);
    assert!(
        leaves.iter().all(|runs| *runs >= 1),
        "each change runs native again: {leaves:?}"
    );
}
