use crate::compiled_ext_traits::*;
use quench_runtime::ExecutionMode;
use quench_runtime::test_host::TestHost;
use quench_runtime::vm::program_store;

#[path = "tests/lane_unit_loops.rs"]
mod lane_unit_loops;
#[path = "tests/region_specialized_loops.rs"]
mod region_specialized_loops;

/// A VM in `mode` with the lane's JIT diagnostics on and entry specializations off, and lane
/// methods on when `lane_methods` is set.
fn osr_vm(host: TestHost, mode: ExecutionMode, lane_methods: bool) -> quench_runtime::vm::Vm {
    let mut vm = quench_runtime::test_support::vm(host);
    quench_runtime::vm::engine_calls::EngineVm::set_execution_mode(&mut vm, mode);
    vm.programs.enable_js_jit_diagnostics();
    if lane_methods {
        vm.programs.enable_js_lane_methods();
    }
    vm.programs.disable_js_entry_specializations();
    vm
}

/// Asserts that the lane OSR path ran in `vm`.
fn assert_osr_ran(vm: &quench_runtime::vm::Vm) {
    assert!(
        vm.tier_events()
            .count(quench_runtime::vm::tier_events::Event::OsrRun)
            > 0,
        "the lane OSR path ran"
    );
}

/// Runs `source` compiled with lane methods on, asserts that it throws `expected` and that the
/// lane OSR path ran.
fn assert_throws_after_osr(source: &str, file: &str, expected: i32) {
    let program = quench_runtime::Engine::specialize(source, file).unwrap();
    let mut vm = osr_vm(TestHost::default(), ExecutionMode::Compiled, true);
    let error = quench_runtime::test_support::execute(&mut vm, &program).unwrap_err();
    assert_eq!(
        error.thrown_value(),
        Some(quench_runtime::Value::integer(expected))
    );
    assert_osr_ran(&vm);
}

/// Runs `source` compiled, with OSR diagnostics, to the value it throws, and the native
/// region runs of the function named `name`.
fn thrown_with_native_runs(source: &str, name: &str) -> (Option<quench_runtime::Value>, u64) {
    let program = quench_runtime::Engine::specialize(source, "lane-osr-views.js").unwrap();
    let mut vm = osr_vm(TestHost::default(), ExecutionMode::Compiled, false);
    let thrown = quench_runtime::test_support::execute(&mut vm, &program)
        .unwrap_err()
        .thrown_value();
    let function_id = program.function_named(name).unwrap();
    let views = vm
        .programs
        .views_in_lane(program_store::ProgramId::MAIN)
        .unwrap();
    let osr = views
        .get(function_id)
        .and_then(program_store::derived_lane_view)
        .unwrap()
        .osr_diagnostics(&vm.specializations().borrow());
    (thrown, osr.runs)
}
/// Runs `source` interpreted and compiled with lane OSR, and returns the compiled output,
/// equal to the interpreter's, and the OSR diagnostics of the function named `function`.
pub fn osr_run(
    source: &str,
    function: &str,
) -> (
    Vec<String>,
    quench_runtime::vm::engine_types::OsrDiagnostics,
) {
    let program = quench_runtime::Engine::specialize(source, "lane-osr-admission.js").unwrap();
    let expected = interpreted_lines(&program);
    let (vm, output) = compiled_run(&program);
    assert_eq!(
        *output.borrow(),
        expected,
        "compiled output matches the interpreter"
    );
    let osr = native_osr_diagnostics(&vm, &program, function);
    assert!(osr.runs > 0, "the loop ran natively: {osr:?}");
    let lines = output.borrow().clone();
    (lines, osr)
}

/// The lines `program` prints when interpreted.
fn interpreted_lines(program: &quench_runtime::ResidualProgram) -> Vec<String> {
    let expected = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    quench_runtime::test_support::execute(
        &mut quench_runtime::test_support::vm(quench_runtime::test_host::TestHost::writing_to(
            expected.clone(),
        )),
        program,
    )
    .unwrap();

    expected.borrow().clone()
}

/// Runs `program` compiled with lane OSR, and returns the VM and the lines it prints.
fn compiled_run(
    program: &quench_runtime::ResidualProgram,
) -> (
    quench_runtime::vm::Vm,
    std::rc::Rc<std::cell::RefCell<Vec<String>>>,
) {
    let output = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let mut vm = osr_vm(TestHost::writing_to(output.clone()), ExecutionMode::Compiled, true);
    quench_runtime::test_support::execute(&mut vm, program).unwrap();
    (vm, output)
}

/// The OSR diagnostics of the function named `function` in the lane views of `vm`'s main program.
fn native_osr_diagnostics(
    vm: &quench_runtime::vm::Vm,
    program: &quench_runtime::ResidualProgram,
    function: &str,
) -> quench_runtime::vm::engine_types::OsrDiagnostics {
    let id = program
        .functions
        .iter()
        .position(|body| {
            body.header()
                .name
                .is_some_and(|name| &program.atoms[name.index()] == function)
        })
        .unwrap();
    let views = vm
        .programs
        .views_in_lane(program_store::ProgramId::MAIN)
        .unwrap();

    views
        .get(id)
        .and_then(program_store::derived_lane_view)
        .unwrap()
        .osr_diagnostics(&vm.specializations().borrow())
}
