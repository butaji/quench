//! AOT bootstrap tests: commonjs sources.

use super::*;

#[test]
fn frozen_module_inputs_reject_conflicting_entries_without_changing_the_manifest() {
    use std::fs;
    let directory =
        std::env::temp_dir().join(format!("quench-assets-conflict-{}", std::process::id()));
    fs::create_dir(&directory).unwrap();
    let entry = directory.join("entry.cjs");
    fs::write(&entry, "throw 1;").unwrap();
    let mut first = SourceManifest::default();
    first.add_module_graph(&entry).unwrap();
    fs::write(&entry, "throw 2;").unwrap();
    let mut second = SourceManifest::default();
    second.add_module_graph(&entry).unwrap();
    assert!(
        first
            .extend(second)
            .unwrap_err()
            .contains("conflicting module input")
    );
    assert_eq!(
        first.assets().files[&entry.canonicalize().unwrap()]
            .bytes
            .as_ref(),
        b"throw 1;"
    );
    assert_eq!(first.units().len(), 1);
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn source_keys_reject_unknown_or_noncanonical_shapes() {
    for parts in [
        vec!["specialized", "script", ""],
        vec!["specialized", "specialized-script:01:0:false", ""],
        vec!["specialized", "specialized-script:0:0:yes", ""],
        vec!["specialized", "specialized-script:0:0:false:jsx", ""],
        vec!["other-mode", ""],
        vec!["unspecialized", ""],
    ] {
        assert!(NativeSourceKey::new("unit", &parts).is_err(), "{parts:?}");
    }
    let key = NativeSourceKey::new(
        "unit",
        &["unspecialized", quench_runtime::GLOBAL_SCRIPT_GOAL, ""],
    )
    .unwrap();
    assert!(NativeJsCompiler::new(true).compile_source(&key).is_err());
}

#[test]
fn manifest_retains_full_source_identity_and_compiles_without_guest_execution() {
    let mut manifest = SourceManifest::default();
    let options = HostScriptOptions {
        typescript: true,
        ..Default::default()
    };
    let goal = options.cache_goal();
    let parts = [
        "specialized",
        &goal,
        "throw ('x' as unknown as number) + 1;",
    ];
    assert!(manifest.insert("unit.cts", &parts).unwrap());
    assert!(!manifest.insert("unit.cts", &parts).unwrap());
    assert!(manifest.insert("other.cts", &parts).unwrap());
    assert!(
        manifest
            .insert("unit.cts", &["specialized", &goal, "throw 42;"])
            .unwrap()
    );
    assert_eq!(manifest.units().len(), 3);
    let compiled = manifest.compile().unwrap();
    assert_eq!(compiled.units.len(), 3);
    for (index, unit) in compiled.units.iter().enumerate() {
        let module = lower_native_js_module(&unit.program, &format!("unit_{index}")).unwrap();
        assert!(
            !emit_native_module("unit", module.functions, module.data)
                .unwrap()
                .is_empty()
        );
    }
}

#[test]
fn commonjs_hashbang_and_bom_sources_match_node() {
    use std::{fs, process::Command};
    let directory =
        std::env::temp_dir().join(format!("quench source admission, {}", std::process::id()));
    fs::create_dir(&directory).unwrap();
    let sources = [
        "\u{feff}module.exports=42;",
        "#!node\nmodule.exports=42;",
        "#!node\rmodule.exports=42;",
        "#!node\r\nmodule.exports=42;",
        "#!node\u{2028}module.exports=42;",
        "#!node\u{2029}module.exports=42;",
        "\u{feff}#!node\nmodule.exports=42;",
    ];
    for (index, source) in sources.iter().enumerate() {
        fs::write(directory.join(format!("input{index}.cjs")), source).unwrap();
    }
    let entry = directory.join("runner.cjs");
    fs::write(&entry, format!(r#"
const Module = require('module');
const sources = {sources};
function outcome(action) {{ try {{ return ['ok',action()]; }} catch(error) {{ return [error.name,error.message]; }} }}
console.log(JSON.stringify({{
  compiled: sources.map(source => outcome(() => {{ const module=new Module(); module._compile(source,__filename); return module.exports; }})),
  loaded: sources.map((source,index) => outcome(() => require('./input'+index+'.cjs')))
}}));
"#, sources = serde_json::to_string(&sources).unwrap())).unwrap();
    let oracle = Command::new(std::env::var_os("NODE_BIN").unwrap_or_else(|| "node".into()))
        .arg(&entry)
        .output()
        .unwrap();
    assert!(
        oracle.status.success(),
        "{}",
        String::from_utf8_lossy(&oracle.stderr)
    );
    for jit in [false, true] {
        let mut command = Command::new(env!("CARGO_BIN_EXE_quench"));
        if !jit {
            command.arg("--no-jit");
        }
        let actual = command.arg(&entry).output().unwrap();
        assert_eq!(
            actual.status.code(),
            oracle.status.code(),
            "{}",
            String::from_utf8_lossy(&actual.stderr)
        );
        assert_eq!(actual.stdout, oracle.stdout);
        assert_eq!(actual.stderr, oracle.stderr);
    }
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn graph_rechecks_a_dependency_created_after_a_failed_resolution() {
    use std::fs;
    let directory =
        std::env::temp_dir().join(format!("quench-native-later-{}", std::process::id()));
    fs::create_dir(&directory).unwrap();
    let entry = directory.join("entry.cjs");
    fs::write(&entry, "require('./later');").unwrap();
    let first = SourceManifest::default().add_module_graph(&entry).unwrap();
    assert!(
        first
            .requirements
            .iter()
            .any(|edge| matches!(edge, quench::aot::GraphRequirement::Unresolved { .. }))
    );
    fs::write(directory.join("later.js"), "module.exports = 42;").unwrap();
    let second = SourceManifest::default().add_module_graph(&entry).unwrap();
    assert_eq!(second.files.len(), 2);
    assert!(second.requirements.is_empty());
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn builtin_esm_facades_bypass_commonjs_cache_poisoning_and_share_alias_identity() {
    use std::{fs, process::Command};
    let directory =
        std::env::temp_dir().join(format!("quench-builtin-facade-{}", std::process::id()));
    fs::create_dir_all(&directory).unwrap();
    let entry = directory.join("entry.mjs");
    fs::write(&entry, r#"
import { createRequire } from 'node:module';
const require = createRequire(import.meta.url);
require.cache.fs = { exports: { injected: true } };
const bare = await import('fs');
const prefixed = await import('node:fs');
console.log(JSON.stringify({ identity:bare === prefixed, actual:bare.default === require('node:fs'),
  reader:typeof bare.readFile, poisoned:bare.default.injected === true, cache:require('fs').injected === true }));
"#).unwrap();
    let oracle = Command::new(std::env::var_os("NODE_BIN").unwrap_or_else(|| "node".into()))
        .arg(&entry)
        .output()
        .unwrap();
    assert!(
        oracle.status.success(),
        "{}",
        String::from_utf8_lossy(&oracle.stderr)
    );
    for jit in [false, true] {
        let mut command = Command::new(env!("CARGO_BIN_EXE_quench"));
        if !jit {
            command.arg("--no-jit");
        }
        let actual = command.arg(&entry).output().unwrap();
        assert_eq!(
            actual.status.code(),
            oracle.status.code(),
            "{}",
            String::from_utf8_lossy(&actual.stderr)
        );
        assert_eq!(actual.stdout, oracle.stdout);
        assert_eq!(actual.stderr, oracle.stderr);
    }
    fs::remove_dir_all(directory).unwrap();
}
