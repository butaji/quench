//! Node child-process conformance tests: commonjs cache.

use super::*;

#[test]
fn util_styles_match_node_ansi_aliases_cache_and_iterator_protocol() {
    compare_node_command(
        |command| {
            command.args([
                "-e",
                child_source!("util_styles_match_node_ansi_aliases_cache_and_iterator_protocol.js"),
            ]);
        },
        Duration::from_secs(5),
    );
}

#[test]
fn stack_locations_use_module_urls_and_commonjs_paths() {
    let directory = tempfile::tempdir().unwrap();
    let entry = directory.path().join("entry space # ü.mjs");
    let helper = directory.path().join("capture.cjs");
    std::fs::write(
        &helper,
        child_source!("stack_locations_use_module_urls_and_commonjs_paths.cjs"),
    )
    .unwrap();
    std::fs::write(
        &entry,
        child_source!("stack_locations_use_module_urls_and_commonjs_paths_2.cjs"),
    )
    .unwrap();
    for executable in ["node", env!("CARGO_BIN_EXE_run-parallel")] {
        let mut command = runner_command(executable);
        command.arg(&entry);
        let result =
            quench_node_test::case_process::observe_command(command, Duration::from_secs(15))
                .unwrap();
        assert_eq!(
            result.exit_code,
            Some(0),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        assert_eq!(result.stdout, b"stack-source-identities\n");
        assert!(result.stderr.is_empty());
    }
}

#[test]
fn cli_print_evaluates_script_statements_and_language_completion_like_node() {
    for source in [
        "const x=1; x+2",
        "var x=4; x*3",
        "'first'; const x=1;",
        "if(true){7}else{9}",
        "globalThis.eval=()=>99; 5",
        "const t=require('timers/promises'); t.setTimeout(1000,null,{ref:false}).then(()=>{throw Error('unreferenced timer fired')});",
    ] {
        let observations = observe_node_pair(
            |command| {
                command.args(["-pe", source]);
            },
            Duration::from_secs(5),
        );
        assert_node_pair_matches(&observations, assert_clean_run);
        if !source.contains("t.setTimeout") {
            assert_eq!(observations[0].stdout, observations[1].stdout);
        }
    }
}
regression!(cli_eval_builtin_globals_preserve_lazy_descriptors_cache_and_assignment);
regression!(cli_eval_builtin_globals_use_original_module_identity_and_mutable_require_hook);
regression!(cli_eval_builtin_accessors_preserve_blocked_cache_inherited_setters_and_errors);

const SYNCHRONOUS_ESM_FILES: &[(&str, &str)] = &[
    ("plain.mjs", "export let n=1;export function inc(){n++}"),
    (
        "default.mjs",
        "export default function f(){return 42};export let n=1;export function inc(){n++}",
    ),
    (
        "marker.mjs",
        "export default 42;export const __esModule=false;",
    ),
    (
        "special.mjs",
        "const value={answer:42};export {value as 'module.exports'};export default 7;",
    ),
    (
        "async.mjs",
        "globalThis.asyncStarted=true;await 0;export const done=true;",
    ),
    (
        "parent.mjs",
        "import './async.mjs';globalThis.parentExecuted=true;export const done=true;",
    ),
    ("cycle.mjs", "import './cycle.cjs';export const n=1;"),
    ("cycle.cjs", "module.exports=require('./cycle.mjs');"),
];

#[test]
fn synchronous_esm_require_preserves_namespaces_live_bindings_errors_and_later_imports() {
    let directory = tempfile::tempdir().unwrap();
    write_fixture_files(directory.path(), SYNCHRONOUS_ESM_FILES);
    let entry = directory.path().join("entry.cjs");
    std::fs::write(
        &entry,
        child_source!("synchronous_esm_require_preserves_namespaces_live_bindings_errors_and_later_imports.cjs"),
    )
    .unwrap();
    let observations = compare_node_command(
        |command| {
            command.arg(&entry);
        },
        Duration::from_secs(20),
    );
    assert_node_pair_matches(&observations, |result| {
        let value: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
        assert_eq!(value["complete"], true);
    });
    assert_eq!(observations[0].stdout, observations[1].stdout);
}

#[test]
fn commonjs_cache_mutation_replacement_and_esm_reload_match_node() {
    let directory = tempfile::tempdir().unwrap();
    for (name, source) in [
        (
            "value.cjs",
            "globalThis.loads=(globalThis.loads||0)+1;module.exports={n:loads,cache:require.cache};",
        ),
        ("data.json", "{\"n\":1}"),
        ("failure.cjs", "throw globalThis.failure;"),
        ("default.mjs", "export default 42;"),
        ("namespace.mjs", "export const n=42;"),
    ] {
        std::fs::write(directory.path().join(name), source).unwrap();
    }
    let entry = directory.path().join("entry.cjs");
    std::fs::write(&entry, child_source!("commonjs_cache_mutation_replacement_and_esm_reload_match_node.cjs")).unwrap();
    let observations = compare_node_command(
        |command| {
            command.arg(&entry);
        },
        Duration::from_secs(20),
    );
    assert_node_pair_matches(&observations, |result| {
        let value: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
        assert_eq!(value["complete"], true);
    });
    assert_eq!(observations[0].stdout, observations[1].stdout);
}

/// Writes each `(relative path, contents)` pair below `directory`, creating parent folders.
fn write_fixture_files(directory: &std::path::Path, files: &[(&str, &str)]) {
    for (name, source) in files {
        let path = directory.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, source).unwrap();
    }
}

const AMBIGUOUS_COMMONJS_FILES: &[(&str, &str)] = &[
    ("esm.js", "export const n=42;"),
    ("meta.js", "globalThis.detectedMeta=import.meta.url;"),
    (
        "lexical.js",
        "const require=42;globalThis.detectedLexical=require;",
    ),
    (
        "destructure.js",
        "const {x:exports}={x:42};globalThis.detectedDestructure=exports;",
    ),
    ("script.js", "var require;module.exports=42;return;"),
    ("string.js", "module.exports='export { imaginary }';"),
    ("await-name.js", "var await=8;module.exports=await/2/2;"),
    ("dynamic.js", "module.exports=()=>import('./esm.js');"),
    (
        "async.js",
        "globalThis.detectedStarted=true;await 0;globalThis.detectedFinished=true;",
    ),
    ("hashbang.js", "#!/usr/bin/env node\nexport const n=42;"),
    ("bom.js", "\u{feff}export const n=42;"),
    ("common/package.json", "{\"type\":\"commonjs\"}"),
    ("common/value.js", "module.exports=42;"),
    ("common/explicit.mjs", "export const n=42;"),
    ("common/no-extension", "module.exports=42;"),
    ("module/package.json", "{\"type\":\"module\"}"),
    ("module/value.js", "export const n=42;"),
    ("module/explicit.cjs", "module.exports=42;"),
    ("module/no-extension", "export const n=42;"),
    ("module/unregistered.txt", "module.exports=42;"),
    ("unknown/package.json", "{\"type\":\"other\"}"),
    ("unknown/value.js", "export const n=42;"),
    ("node_modules/pkg/package.json", "{}"),
    ("node_modules/pkg/index.js", "export const n=42;"),
];

#[test]
fn ambiguous_commonjs_sources_detect_esm_syntax_await_and_wrapper_bindings() {
    let directory = tempfile::tempdir().unwrap();
    write_fixture_files(directory.path(), AMBIGUOUS_COMMONJS_FILES);
    let entry = directory.path().join("entry.cjs");
    std::fs::write(
        &entry,
        child_source!("ambiguous_commonjs_sources_detect_esm_syntax_await_and_wrapper_bindings.cjs"),
    )
    .unwrap();
    let observations = compare_node_command(
        |command| {
            command.arg(&entry);
        },
        Duration::from_secs(20),
    );
    assert_node_pair_matches(&observations, |result| {
        let value: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
        assert_eq!(value["complete"], true);
    });
    assert_eq!(
        String::from_utf8_lossy(&observations[0].stdout),
        String::from_utf8_lossy(&observations[1].stdout)
    );
}

node_test! { cli_version_aliases_use_the_configured_sdk_and_short_circuit_before_guest_execution, "test-cli-version-order.js" }

node_test! { module_cache_protocol_types_come_from_configured_sdk_and_preserve_native_descriptors, "test-module-cache-protocol.js", &["--expose-internals", "--no-warnings"] }
regression!(require_resolve_options_paths_resolve_paths_and_global_paths_match_node);
