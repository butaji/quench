//! Wasm runtime tests: selective tiering.

use super::*;
use crate::compiled::CompiledProgramOps1 as _;

// Loop work is credited at lane safepoints; profiled builds run no lane.
#[cfg(not(quench_profiled))]
#[test]
fn compiled_wasm_selective_tiering_promotes_a_function_by_its_loop_work() {
    // One entry runs this many iterations: below the call threshold in entries, far
    // above it in backward jumps (`TIERS.wasm.backedges_per_entry`).
    const ITERATIONS: i32 = 40_000;
    let module = lower_promotion_module(accumulating_loop_root(ITERATIONS));
    let expected = Some((1..=ITERATIONS).fold(0i32, |sum, value| sum.wrapping_add(value)));
    let function = module.select_function(0).unwrap();
    let mut vm = Vm::new(quench_runtime::SystemHost);
    vm.program_state.programs.keep_wasm_modules_selective();
    assert_eq!(vm.execute_wasm_i32(&function, &[]).unwrap(), expected);
    let program = vm
        .programs
        .find_shared(&function.module.program)
        .expect("registered Wasm program");
    vm.set_execution_mode(quench_runtime::ExecutionMode::Compiled);
    // Selective mode: no eager artifact, as in `..._promotes_a_hot_fast_call_known`.
    vm.program_state.programs.set_compiled(program, None);

    assert_eq!(vm.execute_wasm_i32(&function, &[]).unwrap(), expected);
    assert_loop_work_stops_short_of_promotion(&vm, program);

    assert_eq!(vm.execute_wasm_i32(&function, &[]).unwrap(), expected);
    let tier = vm
        .programs
        .wasm_tier(program, 0)
        .expect("the next entry promoted the looping function");
    assert_eq!(tier.native_entries(0), Some(1));
}

/// A root that sums `iterations` down to 1 in one loop, with local 0 counting down.
fn accumulating_loop_root(iterations: i32) -> Vec<Operator<'static>> {
    vec![
        Operator::I32Const { value: iterations },
        Operator::LocalSet { local_index: 0 },
        Operator::I32Const { value: 0 },
        Operator::LocalSet { local_index: 1 },
        Operator::Loop {
            blockty: wasmparser::BlockType::Empty,
        },
        Operator::LocalGet { local_index: 1 },
        Operator::LocalGet { local_index: 0 },
        Operator::I32Add,
        Operator::LocalSet { local_index: 1 },
        Operator::LocalGet { local_index: 0 },
        Operator::I32Const { value: -1 },
        Operator::I32Add,
        Operator::LocalTee { local_index: 0 },
        Operator::BrIf { relative_depth: 0 },
        Operator::End,
        Operator::LocalGet { local_index: 1 },
        Operator::End,
    ]
}

fn lower_promotion_module(root: Vec<Operator<'static>>) -> quench_runtime::WasmI32Function {
    let module = quench_runtime::Engine::lower_wasm_i32_module(
        "compiled-wasm-selective-backedge-promotion",
        0,
        [(0, 2, true, root)]
            .into_iter()
            .map(|(params, locals, result, ops)| (params, locals, result, ops.into_iter().map(Ok))),
    )
    .unwrap();
    module
}

/// Asserts that the loop work of one entry does not compile function 0 inside the loop,
/// and leaves its counter one entry short of the promotion threshold.
fn assert_loop_work_stops_short_of_promotion(
    vm: &Vm,
    program: quench_runtime::vm::program_store::ProgramId,
) {
    assert!(
        vm.program_state.programs.wasm_tier(program, 0).is_none(),
        "an entry never compiles mid-loop"
    );
    assert!(
        matches!(vm.program_state.programs.wasm_tier_state(program, 0), Some(super::super::super::program_store::WasmTierState::Counting(n)) if n == quench_runtime::vm::tier_policy::TierRows::PROCESS.table().wasm.promotion_entries - 1),
        "the loop's work stops one short of the threshold"
    );
}

// Loop work is credited at lane safepoints; profiled builds run no lane.
#[cfg(not(quench_profiled))]
#[test]
fn compiled_wasm_selective_module_compiles_whole_after_its_interpreted_work() {
    // The work at which this test's module compiles whole (never by time).
    const WORK: u32 = 64;
    let iterations = escalation_loop_iterations(WORK);
    let module = lower_escalation_module();
    let function = module.select_function(0).unwrap();
    let mut vm = Vm::new(quench_runtime::SystemHost);
    vm.program_state
        .programs
        .compile_wasm_modules_after_work(WORK);
    assert_eq!(vm.execute_wasm_i32(&function, &[1]).unwrap(), Some(1));
    let program = vm
        .programs
        .find_shared(&function.module.program)
        .expect("registered Wasm program");
    vm.set_execution_mode(quench_runtime::ExecutionMode::Compiled);
    // Selective mode: no eager artifact.
    vm.program_state.programs.set_compiled(program, None);

    assert_eq!(
        vm.execute_wasm_i32(&function, &[iterations]).unwrap(),
        Some(iterations)
    );
    assert!(
        matches!(vm.program_state.programs.compiled(program), Some(None)),
        "the module compiles between calls, never inside a loop"
    );
    assert_next_entry_compiles_the_whole_module(&mut vm, &function, program);
}

/// The loop count of one entry that runs through `work` plus one entry's worth of
/// backward jumps.
fn escalation_loop_iterations(work: u32) -> i32 {
    i32::try_from(
        (work + 1)
            * quench_runtime::vm::tier_policy::TierRows::PROCESS
                .table()
                .wasm
                .backedges_per_entry,
    )
    .unwrap()
}

/// A one-parameter function whose loop counts its parameter down to zero.
fn lower_escalation_module() -> quench_runtime::WasmI32Function {
    let root = vec![
        Operator::LocalGet { local_index: 0 },
        Operator::LocalSet { local_index: 1 },
        Operator::Loop {
            blockty: wasmparser::BlockType::Empty,
        },
        Operator::LocalGet { local_index: 1 },
        Operator::I32Const { value: -1 },
        Operator::I32Add,
        Operator::LocalTee { local_index: 1 },
        Operator::BrIf { relative_depth: 0 },
        Operator::End,
        Operator::LocalGet { local_index: 0 },
        Operator::End,
    ];
    quench_runtime::Engine::lower_wasm_i32_module(
        "compiled-wasm-selective-module-escalation",
        0,
        [(1, 1, true, root)]
            .into_iter()
            .map(|(params, locals, result, ops)| (params, locals, result, ops.into_iter().map(Ok))),
    )
    .unwrap()
}

/// Asserts that the next entry of `function` compiles the whole module, leaving no
/// selective artifact.
fn assert_next_entry_compiles_the_whole_module(
    vm: &mut Vm,
    function: &quench_runtime::WasmI32Function,
    program: quench_runtime::vm::program_store::ProgramId,
) {
    assert_eq!(vm.execute_wasm_i32(function, &[1]).unwrap(), Some(1));
    let whole = vm
        .programs
        .compiled(program)
        .flatten()
        .expect("the next entry compiled the whole module");
    assert_eq!(whole.native_entries(0), Some(1));
    assert!(
        vm.program_state.programs.wasm_tier(program, 0).is_none(),
        "no selective artifact remains"
    );
}

#[test]
fn compiled_wasm_selective_tiering_promotes_a_hot_fast_call_known() {
    let module = lower_fast_call_known_module(root_hot_loop_operators());
    assert_loop_root_calls_known_callee_one(&module);
    let function = module.select_function(0).unwrap();
    let mut vm = Vm::new(quench_runtime::SystemHost);
    vm.program_state.programs.keep_wasm_modules_selective();
    assert_eq!(vm.execute_wasm_i32(&function, &[]).unwrap(), Some(1_680));
    let program = vm
        .programs
        .find_shared(&function.module.program)
        .expect("registered Wasm program");
    vm.set_execution_mode(quench_runtime::ExecutionMode::Compiled);
    // Selective mode has no eager artifact. Recreate that state directly
    // so this regression test does not depend on process environment.
    vm.program_state.programs.set_compiled(program, None);

    assert_eq!(vm.execute_wasm_i32(&function, &[]).unwrap(), Some(1_680));
    assert!(matches!(
        vm.program_state.programs.compiled(program),
        Some(None)
    ));
    assert!(matches!(
        vm.program_state.programs.wasm_tier_state(program, 1),
        Some(
            super::super::super::program_store::WasmTierState::Attempted
                | super::super::super::program_store::WasmTierState::Compiled(_)
        )
    ));
    let tier = vm
        .programs
        .wasm_tier(program, 1)
        .expect("hot `CallKnown` target was promoted");
    // The threshold call enters native code, and the remaining calls in
    // the same loop are routed back through the general native path.
    assert_eq!(tier.native_entries(1), Some(9));
}

/// Asserts that the root of `module` (function 0) calls function 1 as a known callee.
fn assert_loop_root_calls_known_callee_one(module: &quench_runtime::WasmI32Function) {
    let root_code = &module.module.program.function(0);
    let root_instructions = root_code
        .code
        .iter()
        .map(|packed| root_code.widened(*packed))
        .collect::<Vec<_>>();
    assert!(
        root_instructions
            .iter()
            .any(|instruction| instruction.op().is_call_known()
                && instruction.known_function_index() == 1),
        "root instructions: {root_instructions:?}"
    );
}

fn root_hot_loop_operators() -> Vec<Operator<'static>> {
    vec![
        Operator::I32Const { value: 40 },
        Operator::LocalSet { local_index: 0 },
        Operator::I32Const { value: 0 },
        Operator::LocalSet { local_index: 1 },
        Operator::Loop {
            blockty: wasmparser::BlockType::Empty,
        },
        Operator::LocalGet { local_index: 1 },
        Operator::Call { function_index: 1 },
        Operator::I32Add,
        Operator::LocalSet { local_index: 1 },
        Operator::LocalGet { local_index: 0 },
        Operator::I32Const { value: -1 },
        Operator::I32Add,
        Operator::LocalTee { local_index: 0 },
        Operator::BrIf { relative_depth: 0 },
        Operator::End,
        Operator::LocalGet { local_index: 1 },
        Operator::End,
    ]
}

fn lower_fast_call_known_module(root: Vec<Operator<'static>>) -> quench_runtime::WasmI32Function {
    let module = quench_runtime::Engine::lower_wasm_i32_module(
        "compiled-wasm-selective-fast-call-known",
        0,
        [
            (0, 2, true, root),
            (
                0,
                0,
                true,
                vec![Operator::Call { function_index: 2 }, Operator::End],
            ),
            (
                0,
                0,
                true,
                vec![Operator::Call { function_index: 3 }, Operator::End],
            ),
            (
                0,
                0,
                true,
                vec![Operator::I32Const { value: 42 }, Operator::End],
            ),
        ]
        .into_iter()
        .map(|(params, locals, result, ops)| (params, locals, result, ops.into_iter().map(Ok))),
    )
    .unwrap();
    module
}
