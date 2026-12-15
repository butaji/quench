//! Checks every `fixtures/output` file (parsed by `test_host::fixtures`) in the forms its
//! `// forms:` line names, default `Plain`. `Modes` runs the source in both execution modes;
//! `Unspecialized` also compiles it unspecialized, on a host with `$262`, and all four runs agree.
use crate::test_host::{TestHost, fixtures, on_worker_stack, printed_program};
use std::{cell::RefCell, rc::Rc};

/// The program `source` compiles to, specialized or not (only JavaScript has an unspecialized form).
fn compile(name: &str, source: &str, specialized: bool) -> crate::ResidualProgram {
    let program = if name.ends_with(".mts") {
        crate::Engine::specialize_typescript_module(source, name)
    } else if name.ends_with(".ts") {
        crate::Engine::specialize_typescript(source, name)
    } else if specialized {
        crate::Engine::specialize(source, name)
    } else {
        crate::Engine::specialize_unspecialized(source, name)
    };
    program.unwrap()
}

/// What `program` prints in `mode` on a host that has `$262` when `test262`, its hot functions
/// compiled to lane bodies where the mode compiles.
fn printed_in_mode(
    program: &crate::ResidualProgram,
    mode: crate::ExecutionMode,
    test262: bool,
) -> Vec<String> {
    let output = Rc::new(RefCell::new(Vec::new()));
    let host = TestHost::writing_to(output.clone());
    let host = if test262 { host.with_test262() } else { host };
    let mut vm = crate::vm::Vm::new(host);
    vm.set_memory_policy(crate::MemoryPolicy::Throughput);
    vm.set_execution_mode(mode);
    if matches!(mode, crate::ExecutionMode::Compiled) {
        vm.programs.enable_js_lane_methods();
    }
    vm.execute(program).unwrap();
    output.take()
}

/// The lines `program` prints in both execution modes, which must agree.
fn printed_in_both_modes(program: &crate::ResidualProgram, test262: bool) -> Vec<String> {
    let interpreted = printed_in_mode(program, crate::ExecutionMode::Interpreted, test262);
    assert_eq!(
        printed_in_mode(program, crate::ExecutionMode::Compiled, test262),
        interpreted
    );
    interpreted
}

/// The lines `source` prints in both execution modes, which must agree.
pub(crate) fn in_both_modes(source: &str) -> Vec<String> {
    printed_in_both_modes(&compile("fixture.js", source, true), false)
}

/// The lines the fixture `name` with `source` prints, by its `form`.
fn printed_fixture(name: &str, source: &str, form: Form) -> Vec<String> {
    match form {
        Form::Plain => printed_program(&compile(name, source, true)),
        Form::Modes => printed_in_both_modes(&compile(name, source, true), false),
        Form::Unspecialized => {
            let [specialized, unspecialized] = [true, false]
                .map(|specialized| printed_in_both_modes(&compile(name, source, specialized), true));
            assert_eq!(specialized, unspecialized, "unspecialized compilation");
            specialized
        }
    }
}

#[derive(Clone, Copy, Debug)]
enum Form {
    Plain,
    Modes,
    Unspecialized,
}

impl Form {
    fn named(name: &str) -> Option<Self> {
        [Self::Plain, Self::Modes, Self::Unspecialized]
            .into_iter()
            .find(|form| format!("{form:?}") == name)
    }
}

#[test]
fn output_fixtures_print_their_expected_lines() {
    let dir = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/output"));
    let mut failures = Vec::new();
    for fixture in fixtures(dir) {
        let forms: Vec<Form> = match fixture.forms() {
            Some(names) => names
                .into_iter()
                .map(|name| Form::named(name).unwrap())
                .collect(),
            None => vec![Form::Plain],
        };
        for form in forms {
            let lines = on_worker_stack(|| printed_fixture(&fixture.name, &fixture.source, form));
            if lines != fixture.expected {
                failures.push(format!("{}: printed {lines:?}", fixture.name));
            }
        }
    }
    assert!(failures.is_empty(), "fixtures printing other lines: {failures:#?}");
}
