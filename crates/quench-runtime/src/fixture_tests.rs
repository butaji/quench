//! Checks every `fixtures/output/*` file: its source must print the lines its trailing
//! `// expect:` lines name, as the engine's `output_fixtures_print_their_expected_lines` does.
//! A `.ts` file is a TypeScript script and a `.mts` file a TypeScript module; any other file is
//! JavaScript. A `// prelude: <name>` line prepends `fixtures/output/preludes/<name>.js` to the
//! source. A first line of `// form: modes` runs the source in both execution modes, which must
//! agree; `// form: unspecialized` also compiles it unspecialized, on a host with `$262`, and all
//! four runs must agree.
use crate::test_host::{TestHost, on_worker_stack, printed_program};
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

#[derive(Clone, Copy)]
enum Form {
    Plain,
    Modes,
    Unspecialized,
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

#[test]
fn output_fixtures_print_their_expected_lines() {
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
        let source = match text.lines().find_map(|line| line.strip_prefix("// prelude: ")) {
            Some(prelude) => {
                let file = dir.join("preludes").join(format!("{prelude}.js"));
                std::fs::read_to_string(file).unwrap() + &body
            }
            None => body,
        };
        let form = match text.lines().next() {
            Some("// form: modes") => Form::Modes,
            Some("// form: unspecialized") => Form::Unspecialized,
            _ => Form::Plain,
        };
        let lines = on_worker_stack(|| printed_fixture(&name, &source, form));
        if lines != expected {
            failures.push(format!("{name}: printed {lines:?}"));
        }
    }
    assert!(failures.is_empty(), "fixtures printing other lines: {failures:#?}");
}
