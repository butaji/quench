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
    vm.programs.enable_js_jit_diagnostics();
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

#[test]
fn entry_evidence_belongs_to_one_publication() {
    use crate::compiled::entry_cell::EntryCell;
    let cell = EntryCell::new();
    assert_eq!(cell.note_leave(), (0, 1));
    assert_eq!(cell.note_completions(7), 7);
    assert_eq!(cell.note_leave(), (7, 2));
    let max = u64::from(u32::MAX);
    assert_eq!(cell.note_completions(u64::MAX), max);
    assert_eq!(cell.evidence(), (max, 2));
    cell.counters.set(max);
    assert_eq!(cell.note_leave(), (0, max));
    assert_eq!(cell.note_completions(1), 1);
    assert_eq!(cell.evidence(), (1, max));
    cell.reset_evidence();
    assert_eq!(cell.evidence(), (0, 0));
}
