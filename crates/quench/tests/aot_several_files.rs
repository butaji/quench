//! Several files of one module graph compile as one AOT image. `b.mjs` imports `a.mjs` and reads none of its bindings,
//! so the image initializes `a` and then `b`, and prints in that order. In a second image `b.mjs` reads the binding `a.mjs`
//! exports, which the image loads from `a`'s module cell.
use std::path::PathBuf;
use std::process::{Command, Output};

/// Writes the two modules into a fresh scratch directory and returns the importer's path.
fn write_modules() -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("aot_several_files");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create scratch directory");
    std::fs::write(dir.join("a.mjs"), "console.log(\"a\");\n").expect("write a.mjs");
    std::fs::write(dir.join("b.mjs"), "import './a.mjs';\nconsole.log(\"b\");\n").expect("write b.mjs");
    dir.join("b.mjs")
}

/// Writes an exporter whose binding the importer reads into a fresh scratch directory and returns the importer's path.
fn write_export_and_read() -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("aot_several_files_read");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create scratch directory");
    std::fs::write(dir.join("a.mjs"), "export let n = 41;\n").expect("write a.mjs");
    std::fs::write(dir.join("b.mjs"), "import { n } from './a.mjs';\nconsole.log(n + 1);\n").expect("write b.mjs");
    dir.join("b.mjs")
}

/// Writes an exporter's function and an importer that calls it into a fresh scratch directory and returns the importer's
/// path.
fn write_export_and_call() -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("aot_several_files_call");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create scratch directory");
    std::fs::write(dir.join("a.mjs"), "export function answer() { return 42; }\n").expect("write a.mjs");
    std::fs::write(dir.join("b.mjs"), "import { answer } from './a.mjs';\nconsole.log(answer());\n").expect("write b.mjs");
    dir.join("b.mjs")
}

/// Writes an exporter's two-parameter function and an importer that calls it with `40` and `2` into a fresh scratch
/// directory and returns the importer's path.
fn write_export_and_add() -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("aot_several_files_add");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create scratch directory");
    std::fs::write(dir.join("a.mjs"), "export function add(x, y) { return x + y; }\n").expect("write a.mjs");
    std::fs::write(dir.join("b.mjs"), "import { add } from './a.mjs';\nconsole.log(add(40, 2));\n").expect("write b.mjs");
    dir.join("b.mjs")
}

/// Compiles `entry` as an image and runs it, asserting that the compile succeeds.
fn build_and_run(entry: &PathBuf) -> Output {
    let binary = entry.with_extension("bin");
    let built = Command::new(env!("CARGO_BIN_EXE_quench"))
        .arg("compile")
        .arg(entry)
        .arg("-o")
        .arg(&binary)
        .args(["--profile", "experiment"])
        .env_remove("NODE_OPTIONS")
        .output()
        .expect("run quench compile");
    assert!(
        built.status.success(),
        "compile refused: {}",
        String::from_utf8_lossy(&built.stderr)
    );
    Command::new(binary).env_remove("NODE_OPTIONS").output().expect("run the image")
}

#[test]
fn an_importer_prints_after_its_import() {
    let run = build_and_run(&write_modules());
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    assert_eq!(String::from_utf8_lossy(&run.stdout), "a\nb\n");
}

#[test]
fn an_importer_reads_its_exporters_binding() {
    let run = build_and_run(&write_export_and_read());
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    assert_eq!(String::from_utf8_lossy(&run.stdout), "42\n");
}

#[test]
fn an_importer_calls_its_exporters_function() {
    let run = build_and_run(&write_export_and_call());
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    assert_eq!(String::from_utf8_lossy(&run.stdout), "42\n");
}

#[test]
fn an_importer_adds_its_exporters_function_arguments() {
    let run = build_and_run(&write_export_and_add());
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    assert_eq!(String::from_utf8_lossy(&run.stdout), "42\n");
}
