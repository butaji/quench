//! Node child-process conformance tests: process warnings.

use super::*;

#[test]
fn process_warning_policy_preserves_default_listener_removal_suppression_and_startup_descriptors() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-process-warning-policy.js"),
        &[],
    );
}

#[test]
fn process_warning_uses_sdk_identity_and_only_public_option_getters() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-process-warning-sdk-authority.js"),
        &["--expose-internals", "--no-warnings"],
    );
}

#[test]
fn process_rejection_warnings_pass_public_arguments_and_preserve_original_stack() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-process-rejection-warning-arguments.js"),
        &["--unhandled-rejections=warn", "--no-warnings"],
    );
}

#[test]
fn process_default_warning_listener_preserves_sdk_source_without_internal_exposure() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-process-warning-listener-source.js"),
        &[],
    );
}

#[test]
fn process_binding_pending_warnings_follow_sdk_wrapper_native_once_state_and_flag_precedence() {
    let source = include_str!("../../node-tests/test-process-binding-pending-warning.js");
    for flags in [
        vec![],
        vec!["--pending-deprecation"],
        vec!["--pending-deprecation", "--no-deprecation"],
        vec!["--pending-deprecation", "--no-pending-deprecation"],
    ] {
        compare_node_source_with_args(source, &flags);
    }
}

#[test]
fn process_warnings_match_node_without_loading_the_warning_module_graph() {
    // `process.emitWarning` and the default listener are Node's own functions over supplied
    // imports (`process_warning_shared_vm`): forms, validation errors, listener payloads,
    // option handling and the console the listener writes with match Node.
    let directory = tempfile::tempdir().unwrap();
    let scripts = warning_scripts();
    for (name, source) in scripts {
        std::fs::write(directory.path().join(name), source).unwrap();
    }
    for flags in [
        &[][..],
        &["--no-warnings"],
        &[
            "--disable-warning=CustomType",
            "--disable-warning=DeprecationWarning",
        ],
        &["--no-deprecation"],
    ] {
        for (name, _) in scripts {
            compare_script(&directory, name, flags);
        }
    }
}

/// The scripts of the process warning test: each one's name and source.
/// The `forms.mjs` script of the process warning test: every form of `process.emitWarning`.
const FORMS_SCRIPT: &str = r#"
const seen = [];
process.on('warning', (w) => seen.push([w.name, w.message, w.code, w.detail, w instanceof Error, w.stack.split('\n')[0]]));
const source = process.emitWarning.toString();
console.log(process.emitWarning.name, process.emitWarning.length, typeof process.emitWarning.prototype, source.slice(0, source.indexOf(')') + 1));
process.emitWarning('one');
process.emitWarning('two', 'CustomType', 'CODE1');
process.emitWarning('three', { type: 'T', code: 'C', detail: 'more' });
process.emitWarning(new Error('four'));
process.emitWarning('five', 'DeprecationWarning', 'DEP0');
function ctor() { process.emitWarning('six', 'X', undefined, ctor); }
ctor();
process.emitWarning('seven', '');
for (const args of [['eight', 5], [5]]) {
  try { process.emitWarning(...args); } catch (e) { console.log(e.code, e.message); }
}
setTimeout(() => console.log(JSON.stringify(seen)), 10);
"#;

fn warning_scripts() -> [(&'static str, &'static str); 5] {
    [
        ("forms.mjs", FORMS_SCRIPT),
        (
            "replaced.mjs",
            "console.error = (m) => console.log('replaced:', m); process.emitWarning('a');",
        ),
        (
            "grouped.mjs",
            "console.group('g'); process.emitWarning('a'); setTimeout(() => { console.groupEnd(); process.emitWarning('b'); }, 5);",
        ),
        (
            "late.mjs",
            "process.emitWarning('a'); setTimeout(() => { console.error = (m) => console.log('late:', m); process.emitWarning('b'); }, 5);",
        ),
        (
            "custom.mjs",
            "const w = new Error('custom'); w.name = 'Mine'; w.toString = () => 'TOSTRING'; process.emitWarning(w); const v = new Error('z'); v.toString = 1; process.emitWarning(v); process.emitWarning('x', 'Mine');",
        ),
    ]
}

/// The output of a run with the process id and the trace hint's program name made fixed.
fn normalize_output(text: &[u8]) -> String {
    let text = String::from_utf8_lossy(text);
    let mut normalized = String::new();
    for line in text.lines() {
        // The process id, and the program name in the trace hint (`process.argv0`).
        let line = match (line.find("(node:"), line.find(") ")) {
            (Some(start), Some(end)) if start < end => {
                format!("{}(node:PID{}", &line[..start], &line[end..])
            }
            _ => line.to_owned(),
        };
        let line = match (line.find("(Use `"), line.find(" --trace")) {
            (Some(start), Some(end)) if start < end => format!("(Use `PROGRAM{}", &line[end..]),
            _ => line,
        };
        normalized.push_str(&line);
        normalized.push('\n');
    }
    normalized
}

/// Checks that the script `name` run with `flags` behaves the same under Node and the runner.
fn compare_script(directory: &tempfile::TempDir, name: &str, flags: &[&str]) {
    let observations = ["node", env!("CARGO_BIN_EXE_run-parallel")].map(|executable| {
        let mut command = Command::new(executable);
        command.args(flags).arg(directory.path().join(name));
        if executable != "node" {
            command.env(quench::shared_run::CHILD_RUNNER_ENV, "1");
        }
        quench_node_test::case_process::observe_command(command, Duration::from_secs(10)).unwrap()
    });
    assert_eq!(
        observations[0].exit_code, observations[1].exit_code,
        "{name} {flags:?}"
    );
    assert_eq!(
        normalize_output(&observations[0].stdout),
        normalize_output(&observations[1].stdout),
        "{name} {flags:?}"
    );
    assert_eq!(
        normalize_output(&observations[0].stderr),
        normalize_output(&observations[1].stderr),
        "{name} {flags:?}"
    );
}
