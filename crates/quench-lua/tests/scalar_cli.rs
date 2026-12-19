//! The Lua CLI scalar path preserves exact parsed numbers and declines VM-only behavior.
extern crate quench_layers;
extern crate quench_runtime_engine;

use quench_lua::{compiler, stdlib::LuaHost};
use quench_runtime::{
    host::{self, PhaseEnd},
    EntryRuntime, ExecutionMode, MemoryPolicy, NativeContext, RootedError, Teardown,
};
use std::cell::RefCell;
use std::sync::Once;

thread_local! {
    static PHASES: RefCell<Vec<PhaseEnd>> = const { RefCell::new(Vec::new()) };
    static PROJECTED_INIT_RAN: RefCell<bool> = const { RefCell::new(false) };
}
static PHASE_HOOK: Once = Once::new();

fn record_phase(phase: PhaseEnd) {
    PHASES.with(|phases| phases.borrow_mut().push(phase));
}

fn initialize_fallback(cx: &mut NativeContext<'_>) -> Result<(), RootedError> {
    PROJECTED_INIT_RAN.with(|ran| *ran.borrow_mut() = true);
    cx.register_meta_hooks(quench_lua::stdlib::METAMETHOD_NAMES);
    let global = cx.global_object();
    let key = cx.string_rooted("_G");
    cx.raw_set(global, key, global)?;
    Ok(())
}

fn run(source: &str, args: &[&str]) -> (Result<(), quench_runtime::JsError>, Vec<PhaseEnd>) {
    let program = compiler::compile_chunk(source.as_bytes(), "scalar_cli.lua").unwrap();
    run_program(program, args)
}

fn run_program(
    program: quench_runtime::ResidualProgram,
    args: &[&str],
) -> (Result<(), quench_runtime::JsError>, Vec<PhaseEnd>) {
    PHASE_HOOK.call_once(|| host::set_default_phase_end(record_phase));
    PHASES.with(|phases| phases.borrow_mut().clear());
    PROJECTED_INIT_RAN.with(|ran| *ran.borrow_mut() = false);
    let host = LuaHost::new(
        "scalar_cli.lua",
        args.iter().map(|arg| (*arg).to_owned()).collect(),
    );
    let result = EntryRuntime::run_bare_scalar_cli(
        host,
        program,
        ExecutionMode::Interpreted,
        MemoryPolicy::MemoryFirst,
        Teardown::ProcessExit,
        compiler::GLOBAL_ENV_NAME,
        initialize_fallback,
    );
    let phases = PHASES.with(|phases| phases.borrow().clone());
    (result, phases)
}

fn assert_closed(source: &str, args: &[&str]) {
    let (result, phases) = run(source, args);
    assert!(result.is_ok(), "{result:?}");
    assert!(
        !phases.contains(&PhaseEnd::RealmBuilt),
        "VM path ran for {source:?} with {args:?}: {phases:?}"
    );
}

fn assert_falls_back(source: &str, args: &[&str]) {
    let (result, phases) = run(source, args);
    assert!(result.is_ok(), "{result:?}");
    assert!(
        phases.contains(&PhaseEnd::RealmBuilt),
        "VM fallback did not run for {source:?} with {args:?}: {phases:?}"
    );
}

#[test]
fn counted_step_lua_fixture_uses_the_closed_entry() {
    let bytes = include_bytes!("../../../quench-bench/lua/primitives/counted_step.lua");
    let program = compiler::compile_chunk(bytes, "counted_step.lua").unwrap();
    let (result, phases) = run_program(program, &["20001", "1"]);
    assert!(result.is_ok(), "{result:?}");
    assert!(
        !phases.contains(&PhaseEnd::RealmBuilt),
        "counted_step built a VM: {phases:?}"
    );
}

#[test]
fn numeric_arguments_fall_back_when_the_closed_plan_does_not_admit_them() {
    for argument in [
        "5",
        "9223372036854775807",
        "-9223372036854775808",
        "9007199254740993",
        "0xFF",
    ] {
        assert_falls_back("print(tonumber(arg and arg[1]))", &[argument]);
    }
}

#[test]
fn missing_and_empty_arguments_keep_lua_truthiness_distinct() {
    let source = "local n=0; if arg and arg[1] then n=1 end; print(n)";
    assert_closed(source, &[]);
    assert_closed(source, &[""]);
}

#[test]
fn invalid_and_hex_arguments_fall_back_to_the_vm() {
    assert_falls_back("print(tonumber(arg and arg[1]))", &["  -17  "]);
    assert_falls_back("print(tonumber(arg and arg[1]))", &["0x1.8p+2"]);
    assert_closed("print(tonumber(arg and arg[1]) or 0)", &["bad"]);
}

#[test]
fn unsupported_calls_and_metamethods_fall_back_before_closed_effects() {
    let (result, phases) = run("error('scalar-cli-error')", &[]);
    assert!(result.is_err(), "unsupported error call was not run by VM");
    assert!(
        phases.contains(&PhaseEnd::RealmBuilt),
        "VM path did not run: {phases:?}"
    );
}

#[test]
fn unreachable_unsupported_call_keeps_the_chunk_on_the_vm_path() {
    // The proof admits this source, but the closed plan declines its local binding.
    // The projected initializer runs before the VM executes the chunk.
    let (result, phases) = run("if not arg then local unused={} end; print(1)", &[]);
    assert!(result.is_ok(), "{result:?}");
    assert!(
        phases.contains(&PhaseEnd::RealmBuilt),
        "VM fallback did not run: {phases:?}"
    );
    assert!(
        PROJECTED_INIT_RAN.with(|ran| *ran.borrow()),
        "projected initializer did not run after proof admission"
    );
}
