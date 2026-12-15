//! Checks every `fixtures/output/*.js` file: its JS source must print the lines its trailing
//! `// expect:` lines name, as the engine's `output_fixtures_print_their_expected_lines` does.
//! A `// prelude: <name>` line prepends `fixtures/output/preludes/<name>.js` to the source, and a
//! `// form: modes` first line runs the source in both execution modes, which must agree.
use crate::test_host::{TestHost, on_worker_stack, printed};
use std::{cell::RefCell, rc::Rc};

/// What `source` prints in `mode`, its hot functions compiled to lane bodies where the mode compiles.
fn printed_in_mode(source: &str, mode: crate::ExecutionMode) -> Vec<String> {
    let program = crate::Engine::specialize(source, "fixture.js").unwrap();
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = crate::vm::Vm::new(TestHost::writing_to(output.clone()));
    vm.set_memory_policy(crate::MemoryPolicy::Throughput);
    vm.set_execution_mode(mode);
    if matches!(mode, crate::ExecutionMode::Compiled) {
        vm.programs.enable_js_lane_methods();
    }
    vm.execute(&program).unwrap();
    output.take()
}

/// The lines `source` prints in both execution modes, which must agree.
pub(crate) fn in_both_modes(source: &str) -> Vec<String> {
    let interpreted = printed_in_mode(source, crate::ExecutionMode::Interpreted);
    assert_eq!(printed_in_mode(source, crate::ExecutionMode::Compiled), interpreted);
    interpreted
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
        let modes = text.lines().next() == Some("// form: modes");
        let lines = on_worker_stack(|| {
            if modes {
                in_both_modes(&source)
            } else {
                printed(&source, &name)
            }
        });
        if lines != expected {
            failures.push(format!("{name}: printed {lines:?}"));
        }
    }
    assert!(failures.is_empty(), "fixtures printing other lines: {failures:#?}");
}
