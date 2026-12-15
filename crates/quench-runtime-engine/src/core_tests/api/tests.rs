//! Embedding API regressions, by domain.

use super::*;
use crate::ext_traits::*;

use quench_runtime::test_host::TestHost;

#[path = "api_tests/class_eval.rs"]
mod class_eval;
#[path = "api_tests/class_fields.rs"]
mod class_fields;
#[path = "api_tests/constructors.rs"]
mod constructors;
#[path = "api_tests/dates.rs"]
mod dates;
#[path = "api_tests/descriptors.rs"]
mod descriptors;
#[path = "api_tests/errors.rs"]
mod errors;
#[path = "api_tests/gc_roots.rs"]
mod gc_roots;
#[path = "api_tests/generators.rs"]
mod generators;
#[path = "api_tests/modules.rs"]
mod modules;
#[path = "api_tests/regexp.rs"]
mod regexp;
#[path = "api_tests/scopes.rs"]
mod scopes;
#[path = "api_tests/stack_limits.rs"]
mod stack_limits;
#[path = "api_tests/strings.rs"]
mod strings;
#[path = "api_tests/typed_arrays.rs"]
mod typed_arrays;

#[test]
fn a_restored_runtime_adopts_the_process_tier_enrollment_again() {
    let program = Engine::specialize("1;", "restore-tier.js").unwrap();
    let mut builder = Runtime::new(TestHost::default());
    let snapshot = builder.build_snapshot(&program, |_, _| Ok(())).unwrap();
    let mut restored = Runtime::new(TestHost::default());
    restored.set_execution_mode(quench_runtime::ExecutionMode::Compiled);
    assert!(
        restored.vm.methods_enrolled_in_lane(),
        "the mode enrolls the lane-body tier"
    );
    restored
        .restore_snapshot(std::rc::Rc::new(snapshot), &program, |_, _| Ok(()))
        .unwrap();
    assert_eq!(
        restored.execution_mode(),
        quench_runtime::ExecutionMode::Compiled
    );
    assert!(
        restored.vm.methods_enrolled_in_lane(),
        "a restore carries the realm, not the tier enrollment"
    );
}

fn assert_output_in_execution_modes(source: &str, expected: &[&str]) {
    for (mode, compile) in [
        ("specialized", Engine::specialize as fn(&str, &str) -> _),
        ("unspecialized", Engine::specialize_unspecialized),
    ] {
        let host = TestHost::default().with_test262();
        let view = host.clone();
        let mut runtime = Runtime::new(host);
        let program = compile(source, "regression.js").unwrap();
        if let Err(error) = runtime.execute(&program) {
            panic!(
                "{mode}: {} (output: {:?})",
                runtime.format_error(&program, &error),
                view.lines().as_slice(),
            );
        }
        assert_eq!(view.lines().as_slice(), expected, "{mode}");
    }
}

/// Checks every `fixtures/output/*.js` file: its JS source must print its expected lines. A
/// `// form: program` or `// form: vm` first line checks that form instead of the execution modes.
#[test]
fn output_fixtures_print_their_expected_lines() {
    let dir = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/output"));
    let mut paths: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    paths.sort();
    let mut failures = Vec::new();
    for path in paths {
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let text = std::fs::read_to_string(&path).unwrap();
        let (source, expected) = split_output_fixture(&text);
        let form = text.lines().next().unwrap_or_default();
        let passed = std::panic::catch_unwind(|| match form {
            "// form: program" => assert_output_in_program_forms(&source, &name, &expected),
            "// form: vm" => assert_output_in_vm(&source, &name, &expected),
            _ => assert_output_in_execution_modes(&source, &expected),
        })
        .is_ok();
        if !passed {
            failures.push(name);
        }
    }
    assert!(failures.is_empty(), "failing fixtures: {failures:?}");
}

/// Runs `source` in a fresh VM under the default mode: it must print `expected`.
fn assert_output_in_vm(source: &str, name: &str, expected: &[&str]) {
    let output = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let program = Engine::specialize(source, name).unwrap();
    quench_runtime::vm::Vm::new(TestHost::writing_to(output.clone()))
        .execute(&program)
        .unwrap();
    assert_eq!(output.take(), expected);
}

/// Splits a fixture into its JS source (the text before the `// expect:` and `// repeat: N`
/// lines) and the lines they expect, a repeat line standing for N copies of its value.
fn split_output_fixture(text: &str) -> (String, Vec<&str>) {
    const PREFIX: &str = "// expect:";
    const REPEAT: &str = "// repeat: ";
    let is_expectation = |line: &str| line.starts_with(PREFIX) || line.starts_with(REPEAT);
    let body = text.strip_suffix('\n').unwrap_or(text);
    let lines: Vec<&str> = body.split('\n').collect();
    let start = lines
        .iter()
        .rposition(|&line| !is_expectation(line))
        .map_or(0, |i| i + 1);
    let source = lines[..start].join("\n");
    let mut expected = Vec::new();
    for &line in &lines[start..] {
        if let Some(repeat) = line.strip_prefix(REPEAT) {
            let (count, value) = repeat.split_once(' ').unwrap();
            expected.extend(std::iter::repeat_n(value, count.parse().unwrap()));
        } else {
            let value = &line[PREFIX.len()..];
            expected.push(value.strip_prefix(' ').unwrap_or(value));
        }
    }
    (source, expected)
}

/// Runs `program` in a fresh runtime and checks the lines it printed.
fn assert_prints(program: &ResidualProgram, expected: &[&str]) {
    let host = TestHost::default().with_test262();
    let view = host.clone();
    Runtime::new(host).execute(program).unwrap();
    assert_eq!(view.lines().as_slice(), expected);
}

/// Writes `program` to a temp file, reads it back, and removes the file.
fn binary_round_trip(program: &ResidualProgram, name: &str) -> ResidualProgram {
    let path = std::env::temp_dir().join(format!("quench-{name}-{}", std::process::id()));
    program.write_binary(&path).unwrap();
    let decoded = ResidualProgram::read_binary(&path).unwrap();
    std::fs::remove_file(path).unwrap();
    decoded
}

/// Checks `source` prints `expected` in both engine modes, and again after a binary round trip.
fn assert_output_in_program_forms(source: &str, name: &str, expected: &[&str]) {
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        let program = compile(source, name).unwrap();
        let decoded = binary_round_trip(&program, name);
        assert_prints(&program, expected);
        assert_prints(&decoded, expected);
    }
}

#[test]
fn generic_reference_matches_specialized_output() {
    let source = "var proto = { answer: 41 }; var other = Object.create({ answer: 1 }); var object = Object.create(proto); object.add = function(value) { return value + 1; }; function read(value) { return value.answer; } print(read(object) + read(other) + object.add(1));";
    let optimized_host = TestHost::default().with_test262();
    let optimized_view = optimized_host.clone();
    let mut optimized = Runtime::new(optimized_host);
    let optimized_program = Engine::specialize(source, "optimized.js").unwrap();
    assert!(optimized_program.specialized);
    assert!(optimized_program.cache_sites.get() > 0);
    assert!(optimized_program.functions.iter().any(|function| {
        function
            .code
            .iter()
            .any(|instruction| instruction.op() == quench_runtime::bytecode::Op::GetField)
    }));
    optimized.execute(&optimized_program).unwrap();

    let generic_host = TestHost::default().with_test262();
    let generic_view = generic_host.clone();
    let mut generic = Runtime::new(generic_host);
    let generic_program = Engine::specialize_unspecialized(source, "generic.js").unwrap();
    assert!(!generic_program.specialized);
    generic.execute(&generic_program).unwrap();

    assert_eq!(
        optimized_view.lines().as_slice(),
        generic_view.lines().as_slice()
    );
}

#[test]
fn wide_instruction_side_table_executes_through_the_general_core() {
    let source = format!("print([{}].length);", "0,".repeat(4097));
    let host = TestHost::default().with_test262();
    let view = host.clone();
    let mut runtime = Runtime::new(host);
    let program = Engine::specialize(&source, "wide.js").unwrap();
    assert!(
        program
            .functions
            .iter()
            .any(|function| !function.wide.is_empty())
    );
    let decoded = binary_round_trip(&program, "wide.js");
    assert!(
        decoded
            .functions
            .iter()
            .any(|function| !function.wide.is_empty())
    );
    runtime.execute(&decoded).unwrap();
    assert_eq!(view.lines().as_slice(), ["4097"]);
}
