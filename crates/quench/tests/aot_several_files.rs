//! Several files of one module graph compile as one AOT image. `b.mjs` imports `a.mjs` and reads none of its bindings,
//! so the image initializes `a` and then `b`, and prints in that order. In a second image `b.mjs` reads the binding `a.mjs`
//! exports, which the image loads from `a`'s module cell.
use std::path::PathBuf;
use std::process::{Command, Output};

#[path = "support/aot_compile.rs"]
mod aot_compile;

use aot_compile::compile_experiment;

/// Writes `a.mjs` and `b.mjs` into a fresh scratch directory named `name` and returns the importer's path.
fn write_modules(name: &str, a: &str, b: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create scratch directory");
    std::fs::write(dir.join("a.mjs"), a).expect("write a.mjs");
    std::fs::write(dir.join("b.mjs"), b).expect("write b.mjs");
    dir.join("b.mjs")
}

/// Compiles `entry` as an image and runs it, asserting that the compile succeeds.
fn build_and_run(entry: &PathBuf) -> Output {
    let binary = entry.with_extension("bin");
    let built = compile_experiment(entry, &binary);
    assert!(
        built.status.success(),
        "compile refused: {}",
        String::from_utf8_lossy(&built.stderr)
    );
    Command::new(binary).env_remove("NODE_OPTIONS").output().expect("run the image")
}

#[test]
fn an_importer_prints_after_its_import() {
    let run = build_and_run(&write_modules("aot_several_files", "console.log(\"a\");\n", "import './a.mjs';\nconsole.log(\"b\");\n"));
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    assert_eq!(String::from_utf8_lossy(&run.stdout), "a\nb\n");
}

#[test]
fn an_importer_reads_its_exporters_binding() {
    let run = build_and_run(&write_modules("aot_several_files_read", "export let n = 41;\n", "import { n } from './a.mjs';\nconsole.log(n + 1);\n"));
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    assert_eq!(String::from_utf8_lossy(&run.stdout), "42\n");
}

#[test]
fn an_importer_calls_its_exporters_function() {
    let run = build_and_run(&write_modules("aot_several_files_call", "export function answer() { return 42; }\n", "import { answer } from './a.mjs';\nconsole.log(answer());\n"));
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    assert_eq!(String::from_utf8_lossy(&run.stdout), "42\n");
}

#[test]
fn an_importer_adds_its_exporters_function_arguments() {
    let run = build_and_run(&write_modules("aot_several_files_add", "export function add(x, y) { return x + y; }\n", "import { add } from './a.mjs';\nconsole.log(add(40, 2));\n"));
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    assert_eq!(String::from_utf8_lossy(&run.stdout), "42\n");
}
