use crate::ext_traits::*;
#[test]
fn plain_lane_calls_remain_visible_after_numeric_tier_rejection() {
    let program = quench_runtime::Engine::compile(quench_runtime::ExecutionRequest::script(
        r#"
            function label(value) { return value + '!'; }
            function drive(count) {
                let result;
                for (let index = 0; index < count; index++) result = label(index);
                return result;
            }
            for (let round = 0; round < 4; round++) {
                if (drive(2000) !== '1999!') throw Error('lane call result');
            }
        "#,
        "lane-diagnostic-entries.js",
    ))
    .unwrap();
    let mut vm = quench_runtime::vm::Vm::new(quench_runtime::test_host::TestHost::default());
    vm.set_execution_mode(quench_runtime::ExecutionMode::Compiled);
    vm.program_state.programs.enable_js_jit_diagnostics();
    vm.execute(&program).unwrap();
    let counters = vm
        .programs
        .js_jit_diagnostics
        .as_ref()
        .unwrap()
        .values()
        .find(|counters| counters.function_name.as_deref() == Some("label"))
        .expect("the called function must have diagnostic counters");
    assert!(
        counters.lane_entries > 1000,
        "hot plain calls must stay visible after tier rejection: {} tier entries, {} lane entries",
        counters.entries,
        counters.lane_entries
    );
}
