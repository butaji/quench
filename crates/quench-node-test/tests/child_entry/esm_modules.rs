//! Node child-process conformance tests: esm modules.

use super::*;

#[test]
fn builtin_esm_exports_keep_node_snapshots_of_lazy_members() {
    // `node:fs` builds its streams and library policy on first use; its ESM exports must
    // still be the values the members had when the facade was made (Node's `syncExports`).
    let directory = tempfile::tempdir().unwrap();
    std::fs::write(
        directory.path().join("reexport.mjs"),
        "export * from 'node:fs';",
    )
    .unwrap();
    for (name, source, expected) in builtin_esm_cases() {
        let entry = directory.path().join(format!("{name}.mjs"));
        std::fs::write(&entry, source).unwrap();
        for executable in ["node", env!("CARGO_BIN_EXE_run-parallel")] {
            let mut command = Command::new(executable);
            command.arg(&entry);
            if executable != "node" {
                command.env(quench::shared_run::CHILD_RUNNER_ENV, "1");
            }
            let result =
                quench_node_test::case_process::observe_command(command, Duration::from_secs(10))
                    .unwrap();
            assert_eq!(
                result.exit_code,
                Some(0),
                "{name} {executable}: {}",
                String::from_utf8_lossy(&result.stderr)
            );
            assert_eq!(
                String::from_utf8_lossy(&result.stdout),
                expected,
                "{name} {executable}"
            );
        }
    }
}

/// The `node:fs` ESM cases: each one's name, module source and the output Node prints for it.
fn builtin_esm_cases() -> [(&'static str, &'static str, &'static str); 4] {
    [
        (
            "read",
            "import * as fs from 'node:fs'; import { ReadStream as R } from './reexport.mjs';
             import { createRequire } from 'node:module';
             const cjs = createRequire(import.meta.url)('fs');
             const d = Object.getOwnPropertyDescriptor(fs, 'WriteStream');
             let n = 0; for (let i = 0; i < 2000; i++) if (typeof fs.createWriteStream === 'function') n++;
             console.log(typeof fs.ReadStream, fs.ReadStream === cjs.ReadStream, fs.ReadStream.name,
               R === fs.ReadStream, typeof d.value, d.writable, d.enumerable, d.configurable,
               d.value.name, Object.keys(fs).includes('createReadStream'), n);",
            "function true ReadStream true function true true false WriteStream true 2000\n",
        ),
        (
            "write",
            "import * as fs from 'node:fs'; import { createRequire } from 'node:module';
             const cjs = createRequire(import.meta.url)('fs');
             cjs.ReadStream = 1; delete cjs.WriteStream; cjs.glob = 'g';
             console.log(typeof fs.ReadStream, cjs.ReadStream, typeof fs.WriteStream,
               'WriteStream' in cjs, typeof fs.glob, cjs.glob);",
            "function 1 function false function g\n",
        ),
        (
            "named",
            "import { createReadStream, glob } from 'node:fs'; import * as fs from 'node:fs';
             console.log(typeof createReadStream, typeof glob, createReadStream === fs.createReadStream);",
            "function function true\n",
        ),
        (
            "materialized",
            "import { createRequire } from 'node:module';
             const cjs = createRequire(import.meta.url)('fs');
             const original = cjs.WriteStream; const fs = await import('node:fs');
             cjs.WriteStream = 2; console.log(fs.WriteStream === original, cjs.WriteStream);",
            "true 2\n",
        ),
    ]
}

const IMPORTED_STRICT_TERMINAL_CALLS_PRESERVE_LOCAL_EXCEPTION_HANDLERS_SOURCE: &str = r#"
function bad() { throw Error('marker'); }
export function caught() { try { return bad(); } catch (error) { return error.message; } }
export function viaParameter(fn) { try { return fn(); } catch (error) { return error.message; } }
export function nested() { try { return bad(); } catch { try { return bad(); } catch { return null; } } }
export function finalized(events) { try { return bad(); } catch { return 42; } finally { events.push('finally'); } }
export { bad };
"#;

const IMPORTED_STRICT_TERMINAL_CALLS_PRESERVE_LOCAL_EXCEPTION_HANDLERS_SOURCE_2: &str = r#"
import { caught, viaParameter, nested, finalized, bad } from './library.mjs';
const events=[];
console.log(JSON.stringify([caught(),viaParameter(bad),nested(),finalized(events),events]));
"#;

#[test]
fn imported_strict_terminal_calls_preserve_local_exception_handlers() {
    let directory = tempfile::tempdir().unwrap();
    std::fs::write(
        directory.path().join("library.mjs"),
        IMPORTED_STRICT_TERMINAL_CALLS_PRESERVE_LOCAL_EXCEPTION_HANDLERS_SOURCE,
    )
    .unwrap();
    let entry = directory.path().join("entry.mjs");
    std::fs::write(
        &entry,
        IMPORTED_STRICT_TERMINAL_CALLS_PRESERVE_LOCAL_EXCEPTION_HANDLERS_SOURCE_2,
    )
    .unwrap();
    for executable in ["node", env!("CARGO_BIN_EXE_run-parallel")] {
        let mut command = Command::new(executable);
        command.arg(&entry);
        if executable != "node" {
            command.env(quench::shared_run::CHILD_RUNNER_ENV, "1");
        }
        let result =
            quench_node_test::case_process::observe_command(command, Duration::from_secs(15))
                .unwrap();
        assert_eq!(
            result.exit_code,
            Some(0),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        assert_eq!(
            result.stdout,
            b"[\"marker\",\"marker\",null,42,[\"finally\"]]\n"
        );
        assert!(result.stderr.is_empty());
    }
}

#[test]
fn cyclic_esm_instantiates_live_bindings_before_running_dependencies() {
    for (fixture, expected) in [
        ("esm-graph", "cyclic-esm-live-bindings\n"),
        ("esm-errors", "esm-link-error-retry\n"),
    ] {
        let entry = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!(
            "../../tests/npm-top300/regressions/{fixture}/entry.mjs"
        ));
        for executable in ["node", env!("CARGO_BIN_EXE_run-parallel")] {
            let mut command = Command::new(executable);
            command.arg(&entry);
            if executable != "node" {
                command.env(quench::shared_run::CHILD_RUNNER_ENV, "1");
            }
            let result =
                quench_node_test::case_process::observe_command(command, Duration::from_secs(15))
                    .unwrap();
            assert_eq!(
                result.exit_code,
                Some(0),
                "{}",
                String::from_utf8_lossy(&result.stderr)
            );
            assert_eq!(result.stdout, expected.as_bytes());
            assert!(result.stderr.is_empty());
        }
    }
}

#[test]
fn console_formats_module_values_without_a_global_require() {
    let directory = tempfile::tempdir().unwrap();
    let entry = directory.path().join("entry.mjs");
    std::fs::write(
        &entry,
        r#"
import util from 'node:util';
util.format=()=>{throw Error('public formatter replacement was used')};
util.formatWithOptions=util.format;
console.log(null,undefined,42);
console.log('%s:%d:%j','answer',42,{value:null});
console.log(null,undefined);
"#,
    )
    .unwrap();
    for executable in ["node", env!("CARGO_BIN_EXE_run-parallel")] {
        let mut command = Command::new(executable);
        command.arg(&entry);
        if executable != "node" {
            command.env(quench::shared_run::CHILD_RUNNER_ENV, "1");
        }
        let result =
            quench_node_test::case_process::observe_command(command, Duration::from_secs(15))
                .unwrap();
        assert_eq!(
            result.exit_code,
            Some(0),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        assert_eq!(
            result.stdout,
            b"null undefined 42\nanswer:42:{\"value\":null}\nnull undefined\n"
        );
        assert!(result.stderr.is_empty());
    }
}

#[test]
fn json_import_attributes_parse_the_original_payload() {
    compare_node_stream_source(
        r#"
const fs=require('fs'),path=require('path'),os=require('os'),assert=require('assert');
const dir=fs.mkdtempSync(path.join(os.tmpdir(),'quench-json-module-'));
const file=path.join(dir,'value.json');fs.writeFileSync(file,'{"value":[1,null,"hello"]}');
(async()=>{const ns=await import(file,{with:{type:'json'}});assert.deepStrictEqual(ns.default,{value:[1,null,'hello']});console.log(Object.keys(ns).join(','));
fs.writeFileSync(path.join(dir,'bad.json'),']');try{await import(path.join(dir,'bad.json'),{with:{type:'json'}});assert.fail('invalid JSON accepted')}catch(e){console.log(e.name)}
fs.rmSync(dir,{recursive:true,force:true});})();
"#,
    );
}

#[test]
fn esm_import_meta_filename_and_dirname_match_node() {
    compare_node_stream_source(
        r#"
const assert=require('node:assert'),fs=require('node:fs'),os=require('node:os'),path=require('node:path'),{pathToFileURL}=require('node:url');
(async()=>{
 const directory=fs.mkdtempSync(path.join(os.tmpdir(),'quench-import-meta-'));
 const filename=path.join(directory,'fixture.mjs');
 try {
  fs.writeFileSync(filename,'export const values=[import.meta.url,import.meta.filename,import.meta.dirname];');
  const {values}=await import(pathToFileURL(filename).href);
  assert.deepStrictEqual(values,[pathToFileURL(filename).href,filename,directory]);
  console.log(JSON.stringify(values));
 } finally {fs.rmSync(directory,{recursive:true,force:true});}
})().catch(error=>{console.error(error);process.exitCode=1});
"#,
    );
}

#[test]
fn wasm_files_are_es_modules_as_in_node() {
    // Node's `wasm` translator: a `.wasm` file is a module whose namespace holds its
    // instance's exports (globals unwrapped), whose import modules are module specifiers,
    // and which instantiates when it evaluates; an entry `.wasm` runs the same way.
    let directory = tempfile::tempdir().unwrap();
    write_wasm_modules(&directory);
    write_wasm_scripts(&directory);
    let warning = "ExperimentalWarning: Importing WebAssembly module instances is an experimental feature and might change at any time";
    for (entry, expected, warnings) in [
        (
            "namespace.mjs",
            "[ 'add', 'g', 'm', 'mem' ] 42 7 function 5 true [object Module]\nlog 43\n[ 'start' ] true\n",
            1,
        ),
        ("main.wasm", "log 43\n", 1),
        ("patched.mjs", "ExperimentalWarning\n42\n", 0),
    ] {
        check_wasm_entry(&directory, entry, expected, warnings, warning);
    }
}

/// Writes the WebAssembly modules the wasm ES module test imports and instantiates.
fn write_wasm_modules(directory: &tempfile::TempDir) {
    let wat = |name: &str, text: &str| {
        let buffer = wast::parser::ParseBuffer::new(text).unwrap();
        let mut module: wast::Wat = wast::parser::parse(&buffer).unwrap();
        std::fs::write(directory.path().join(name), module.encode().unwrap()).unwrap();
    };
    wat(
        "lib.wasm",
        r#"(module (func (export "add") (param i32 i32) (result i32) local.get 0 local.get 1 i32.add)
        (memory (export "mem") 1) (global (export "g") i32 (i32.const 42)) (global (export "m") (mut i32) (i32.const 7)))"#,
    );
    wat(
        "main.wasm",
        r#"(module (import "./lib.wasm" "g" (global i32)) (import "./lib.wasm" "add" (func $add (param i32 i32) (result i32)))
        (import "./host.mjs" "log" (func $log (param i32)))
        (func (export "start") global.get 0 i32.const 1 call $add call $log) (start 2))"#,
    );
    wat(
        "missing.wasm",
        r#"(module (import "./host.mjs" "nope" (func)))"#,
    );
    wat(
        "reserved-import.wasm",
        r#"(module (import "wasm-js:x" "f" (func)))"#,
    );
    wat(
        "reserved-export.wasm",
        r#"(module (func (export "wasm:f")))"#,
    );
}

/// Writes the host module, the ES module scripts and the warning script of the wasm ES module test.
fn write_wasm_scripts(directory: &tempfile::TempDir) {
    std::fs::write(
        directory.path().join("bad.wasm"),
        b"\0asm\x01\0\0\0\x01\x05",
    )
    .unwrap();
    std::fs::write(
        directory.path().join("host.mjs"),
        "export function log(value) { console.log('log', value); }",
    )
    .unwrap();
    std::fs::write(directory.path().join("namespace.mjs"), "import * as lib from './lib.wasm';
        import { add, g, m } from './lib.wasm';
        console.log(Object.keys(lib), g, m, typeof add, add(2, 3), lib.mem instanceof WebAssembly.Memory,
          Object.prototype.toString.call(lib));
        const main = await import('./main.wasm');
        console.log(Object.keys(main), main === await import('./main.wasm'));
        for (const name of ['bad', 'missing', 'reserved-import', 'reserved-export']) {
          try { await import(`./${name}.wasm`); } catch (error) {
            const path = new URL(`./${name}.wasm`, import.meta.url);
            console.log(name, error.constructor.name, error.message.startsWith(`${path.pathname}: `),
              error.message.replace(path.href, '<url>'));
          }
        }").unwrap();
    // The warning goes through the public `process.emitWarning` as it is when it warns.
    std::fs::write(
        directory.path().join("patched.mjs"),
        "process.emitWarning = (message, type) => console.log(type);
        console.log((await import('./lib.wasm')).g);",
    )
    .unwrap();
}

/// Runs `entry` under Node and under the runner, and checks its output, exit, errors and warnings.
fn check_wasm_entry(
    directory: &tempfile::TempDir,
    entry: &str,
    expected: &str,
    warnings: usize,
    warning: &str,
) {
    for executable in ["node", env!("CARGO_BIN_EXE_run-parallel")] {
        let mut command = Command::new(executable);
        command.arg(directory.path().join(entry));
        if executable != "node" {
            command.env(quench::shared_run::CHILD_RUNNER_ENV, "1");
        }
        let result =
            quench_node_test::case_process::observe_command(command, Duration::from_secs(10))
                .unwrap();
        let stdout = String::from_utf8_lossy(&result.stdout);
        let stderr = String::from_utf8_lossy(&result.stderr);
        assert_eq!(result.exit_code, Some(0), "{entry} {executable}: {stderr}");
        let errors: Vec<_> = stdout.lines().skip(expected.lines().count()).collect();
        assert!(
            stdout.starts_with(expected),
            "{entry} {executable}: {stdout}"
        );
        assert_eq!(
            stderr.matches(warning).count(),
            warnings,
            "{entry} {executable}: {stderr}"
        );
        if entry == "namespace.mjs" {
            assert_namespace_errors(&errors, executable, &stdout);
        }
    }
}

/// Checks the errors the namespace entry prints for its invalid imports: their kinds, their order and their text.
fn assert_namespace_errors(errors: &[&str], executable: &str, stdout: &str) {
    assert_eq!(errors.len(), 4, "{executable}: {stdout}");
    assert!(
        errors[0].starts_with("bad CompileError true "),
        "{executable}: {}",
        errors[0]
    );
    assert!(
        errors[1].starts_with("missing LinkError false "),
        "{executable}: {}",
        errors[1]
    );
    assert_eq!(
        errors[2], "reserved-import LinkError false Invalid Wasm import \"wasm-js:x\" in <url>",
        "{executable}"
    );
    assert_eq!(
        errors[3], "reserved-export LinkError false Invalid Wasm export name \"wasm:f\" in <url>",
        "{executable}"
    );
}
