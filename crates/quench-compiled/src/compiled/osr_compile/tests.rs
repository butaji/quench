use crate::compiled::diagnostics::{DumpSite, dump_native_code, native_dump_directory};
use quench_emit::jit_backend::NativeCompileRejection;
use crate::compiled::lane_method_ext::publish_body;
use quench_runtime::vm::program_store;
use crate::compiled_ext_traits::*;
use cranelift_codegen::ir::{self, types};
use quench_emit::{Builder, FunctionBuilderContext, Variable};
use std::rc::Rc;
use crate::compiled::base_region::function::{Body, BodySpec, build_region};
use crate::compiled::lane_compile::LaneDependencies;
use crate::compiled::region_facts::StableFacts;
use crate::compiled::tier_policy::Tiers;
use crate::compiled::{
    CompiledOsrRegion, LaneHelpers, LoopRegion, NativeFieldLoad,
    Observation, lane_unit, };
use crate::compiled_ext_traits::*;
use quench_runtime::code_dependencies::Invalidation;
use crate::compiled::osr_compile::base_pending::loop_pending;
use crate::compiled::osr_compile::loop_shapes::*;
use crate::compiled::osr_compile::pending::PendingOsrRegionOps1;
use crate::compiled::DirectCallee;
use crate::compiled::osr_compile::calls::{CallCode, RegionCalls};
use quench_runtime::bytecode::{FieldLookup, Function, ResidualProgram};
use quench_runtime::vm::global_facts::GlobalTable;
use quench_runtime::vm::engine_types::OsrFacts;

#[path = "tests/lane_unit_loops.rs"]
mod lane_unit_loops;
#[path = "tests/region_specialized_loops.rs"]
mod region_specialized_loops;

/// Runs `source` compiled, with OSR diagnostics, to the value it throws, and the native
/// region runs of the function named `name`.
fn thrown_with_native_runs(source: &str, name: &str) -> (Option<quench_runtime::Value>, u64) {
    let program = quench_runtime::Engine::specialize(source, "lane-osr-views.js").unwrap();
    let mut vm = quench_runtime::test_support::vm(quench_runtime::test_host::TestHost::default());
    quench_runtime::vm::engine_calls::EngineVm::set_execution_mode(
        &mut vm,
        quench_runtime::ExecutionMode::Compiled,
    );
    vm.programs.enable_js_jit_diagnostics();
    vm.programs.disable_js_entry_specializations();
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
    (thrown, osr.native_region_runs)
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
    assert!(osr.native_region_runs > 0, "the loop ran natively: {osr:?}");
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
    let mut vm = quench_runtime::test_support::vm(quench_runtime::test_host::TestHost::writing_to(
        output.clone(),
    ));
    quench_runtime::vm::engine_calls::EngineVm::set_execution_mode(
        &mut vm,
        quench_runtime::ExecutionMode::Compiled,
    );
    vm.programs.enable_js_jit_diagnostics();
    vm.programs.enable_js_lane_methods();
    vm.programs.disable_js_entry_specializations();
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
                .is_some_and(|name| &program.atoms[name as usize] == function)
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
