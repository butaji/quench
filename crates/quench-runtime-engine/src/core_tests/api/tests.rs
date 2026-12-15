//! Embedding API regressions, by domain.

use super::*;
use crate::ext_traits::*;

use crate::test_oracle::{BOTH_FORMS, Form, assert_output, binary_round_trip};
use quench_runtime::test_host::TestHost;

#[path = "api_tests/class_eval.rs"]
mod class_eval;
#[path = "api_tests/constructors.rs"]
mod constructors;
#[path = "api_tests/dates.rs"]
mod dates;
#[path = "api_tests/errors.rs"]
mod errors;
#[path = "api_tests/gc_roots.rs"]
mod gc_roots;
#[path = "api_tests/modules.rs"]
mod modules;
#[path = "api_tests/scopes.rs"]
mod scopes;
#[path = "api_tests/stack_limits.rs"]
mod stack_limits;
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

/// Runs `source` as `regression.js` in both compile forms, each interpreted: it must print `expected`.
fn assert_output_in_execution_modes(source: &str, expected: &[&str]) {
    assert_output(source, "regression.js", expected, BOTH_FORMS);
}

/// Checks every `fixtures/output/*.js` file: its JS source must print its expected lines. A
/// `// forms: <names>` line (`Form` variant names, comma separated) checks those forms; without
/// one, both compile forms are interpreted. A `// prelude: <name>` line prepends
/// `fixtures/output/preludes/<name>.js` to the source.
#[test]
fn output_fixtures_print_their_expected_lines() {
    // The subset fixtures are sized for the runtime's worker stack, not the test thread's.
    quench_runtime::test_host::on_worker_stack(|| {
        let dir = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/output"));
        let mut paths: Vec<_> = std::fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|path| path.is_file())
            .collect();
        paths.sort();
        let mut failures = Vec::new();
        for path in paths {
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            let text = std::fs::read_to_string(&path).unwrap();
            let (body, expected) = split_output_fixture(&text);
            let prelude = text
                .lines()
                .find_map(|line| line.strip_prefix("// prelude: "));
            let source = match prelude {
                Some(prelude) => {
                    let file = dir.join("preludes").join(format!("{prelude}.js"));
                    std::fs::read_to_string(file).unwrap() + &body
                }
                None => body,
            };
            let forms_line = text
                .lines()
                .find_map(|line| line.strip_prefix("// forms: "));
            let forms: Vec<Form> = match forms_line {
                Some(names) => names
                    .split(", ")
                    .map(|form_name| Form::named(form_name).unwrap())
                    .collect(),
                None => BOTH_FORMS.to_vec(),
            };
            let passed =
                std::panic::catch_unwind(|| assert_output(&source, &name, &expected, &forms))
                    .is_ok();
            if !passed {
                failures.push(name);
            }
        }
        assert!(failures.is_empty(), "failing fixtures: {failures:?}");
    });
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
