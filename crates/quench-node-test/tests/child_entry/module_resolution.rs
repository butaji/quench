//! Node child-process conformance tests: module resolution.

use super::*;

#[test]
fn package_scope_applies_inside_nested_checkouts() {
    let directory = tempfile::tempdir().unwrap();
    std::fs::write(
        directory.path().join("package.json"),
        r#"{"type":"module"}"#,
    )
    .unwrap();
    let nested = directory.path().join("tests/node");
    std::fs::create_dir_all(&nested).unwrap();
    std::fs::write(
        nested.join("entry.js"),
        "export const value = 'package-module'; console.log(value)",
    )
    .unwrap();
    for executable in ["node", env!("CARGO_BIN_EXE_run-parallel")] {
        let mut command = Command::new(executable);
        command
            .current_dir(directory.path())
            .arg("tests/node/entry.js");
        if executable != "node" {
            command.env(quench::shared_run::CHILD_RUNNER_ENV, "1");
        }
        let observation =
            quench_node_test::case_process::observe_command(command, Duration::from_secs(5))
                .unwrap();
        assert!(!observation.timed_out);
        assert_eq!(observation.exit_code, Some(0));
        assert_eq!(observation.stdout, b"package-module\n");
        assert!(observation.stderr.is_empty());
    }
}

const PACKAGE_SCOPE_CASES: [(&str, Option<&str>, &str); 8] = [
    ("inherited", None, "undefined\n"),
    ("empty", Some("{}"), "function\n"),
    ("common", Some(r#"{"type":"commonjs"}"#), "function\n"),
    ("unknown", Some(r#"{"type":"other"}"#), "function\n"),
    (
        "duplicate",
        Some(r#"{"type":"commonjs","type":"module"}"#),
        "undefined\n",
    ),
    ("bom", Some("\u{feff}{\"type\":\"module\"}"), "undefined\n"),
    ("node_modules/plain", None, "function\n"),
    (
        "node_modules/explicit",
        Some(r#"{"type":"module"}"#),
        "undefined\n",
    ),
];

#[test]
fn package_scope_reads_nearest_type_and_stops_at_node_modules() {
    let directory = tempfile::tempdir().unwrap();
    std::fs::write(
        directory.path().join("package.json"),
        r#"{"type":"module"}"#,
    )
    .unwrap();
    for (name, config, expected) in PACKAGE_SCOPE_CASES {
        let scope = directory.path().join(name);
        std::fs::create_dir_all(scope.join("nested")).unwrap();
        if let Some(config) = config {
            std::fs::write(scope.join("package.json"), config).unwrap();
        }
        let entry = scope.join("nested/entry.js");
        std::fs::write(&entry, "console.log(typeof require)").unwrap();
        let observations = observe_node_pair(
            |command| {
                command.arg(&entry);
            },
            Duration::from_secs(10),
        );
        for result in &observations {
            assert_eq!(
                result.exit_code,
                Some(0),
                "{name}: {}",
                String::from_utf8_lossy(&result.stderr)
            );
            assert_eq!(result.stdout, expected.as_bytes(), "{name}");
            assert!(result.stderr.is_empty(), "{name}");
        }
    }
}

#[test]
fn module_node_search_paths_share_resolution_and_preserve_public_hooks() {
    compare_node_stream_source(
        r#"
const Module=require('module'),path=require('path'),assert=require('assert');
for(const input of ['/','/node_modules','/a/node_modules/b/node_modules/c','/a/foo_node_modules','/a/../b/./c','','.','..'])console.log(JSON.stringify([input,Module._nodeModulePaths(input)]));
console.log(JSON.stringify([Module._nodeModulePaths.name,Module._nodeModulePaths.length,Object.getOwnPropertyDescriptor(Module._nodeModulePaths,'name')]));
console.log(JSON.stringify(Reflect.ownKeys(Module._nodeModulePaths).map(String)));
console.log(JSON.stringify(new Module._nodeModulePaths('/construct/node_modules/child')));
for(const value of [undefined,null,1,{},Symbol('x')])try{Module._nodeModulePaths(value)}catch(e){console.log(JSON.stringify([e.name,e.code,e.message]));}
const original=path.resolve,marker={};path.resolve=function(...args){assert.strictEqual(this,path);console.log('resolve-hook',args.length);return '/hook/node_modules/child';};console.log(JSON.stringify(Module._nodeModulePaths(marker)));path.resolve=()=>{throw marker};assert.throws(()=>Module._nodeModulePaths('/absolute'),e=>e===marker);path.resolve=original;
"#,
    );
}

#[test]
fn module_create_require_url_shapes_errors_and_directory_base_match_node() {
    compare_node_stream_source(
        r#"
const fs=require('fs'),path=require('path'),os=require('os'),assert=require('assert');
const {createRequire}=require('module'),{pathToFileURL}=require('url');
console.log(JSON.stringify([Reflect.ownKeys(createRequire).map(String),Object.getOwnPropertyDescriptor(createRequire,'prototype').writable]));
const dir=fs.mkdtempSync(path.join(os.tmpdir(),'quench-create-require-'));
fs.mkdirSync(path.join(dir,'新建文件夹'));fs.writeFileSync(path.join(dir,'新建文件夹','dependency.cjs'),'module.exports=42');
const file=path.join(dir,'新建文件夹','あ.js'),url=pathToFileURL(file),directory=path.dirname(file)+path.sep;
for(const value of [file,url,url.href,pathToFileURL(directory),directory]){const req=createRequire(value);assert.strictEqual(req('./dependency.cjs'),42);assert.strictEqual(req.resolve('./dependency.cjs'),path.join(directory,'dependency.cjs'));}
for(const value of [undefined,null,1,{},'../','https://example.org/x','file://remote/x','file:///a%2Fb','😀'.repeat(100)]){
 try{createRequire(value);assert.fail('accepted invalid value')}catch(e){console.log(JSON.stringify([e.name,e.code,e.message,Object.keys(e),Object.getOwnPropertyDescriptor(e,'message'),e.constructor.name,Reflect.ownKeys(Object.getPrototypeOf(e)).map(String)]));}
}
const log=[],candidate={get href(){log.push('href');return 'file:///irrelevant'},get protocol(){log.push('protocol');return 'file:'},get auth(){log.push('auth')},get path(){log.push('path')},toString(){log.push('toString');return pathToFileURL(directory).href}};
assert.strictEqual(createRequire(candidate)('./dependency.cjs'),42);console.log(JSON.stringify(log));
const marker={};const originalURL=global.URL;global.URL=function(){throw marker};assert.strictEqual(createRequire(url)('./dependency.cjs'),42);global.URL=originalURL;assert.strictEqual((new createRequire(url))('./dependency.cjs'),42);assert.throws(()=>createRequire({get href(){throw marker}}),e=>e===marker);
const coercion={href:'x',protocol:'file:',toString(){throw marker}};assert.throws(()=>createRequire(coercion),e=>e.code==='ERR_INVALID_ARG_VALUE'&&e!==marker);
console.log('url-and-directory');fs.rmSync(dir,{recursive:true,force:true});
"#,
    );
}

#[test]
fn extensionless_entries_use_the_package_module_scope() {
    let directory = tempfile::tempdir().unwrap();
    std::fs::write(
        directory.path().join("package.json"),
        r#"{"type":"module"}"#,
    )
    .unwrap();
    std::fs::write(directory.path().join("dependency.js"), "export default 42;").unwrap();
    let entry = directory.path().join("cli");
    std::fs::write(
        &entry,
        "import value from './dependency.js';console.log(value);",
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
        assert_eq!(result.stdout, b"42\n");
        assert!(result.stderr.is_empty());
    }
}

#[test]
fn module_resolve_filename_uses_the_parent_base_without_loading() {
    compare_node_stream_source(
        r#"
const fs=require('fs'),path=require('path'),os=require('os'),assert=require('assert'),Module=require('module');
const dir=fs.mkdtempSync(path.join(os.tmpdir(),'quench-parent-resolve-'));
fs.writeFileSync(path.join(dir,'dependency.cjs'),'throw Error("must not execute")');
const parent={id:path.join(dir,'noop.js'),filename:path.join(dir,'noop.js'),paths:Module._nodeModulePaths(dir)};
assert.strictEqual(Module._resolveFilename('./dependency.cjs',parent),path.join(dir,'dependency.cjs'));
assert.strictEqual(Module._resolveFilename('fs',parent),'fs');
assert.throws(()=>Module._resolveFilename('./missing.cjs',parent),{code:'MODULE_NOT_FOUND'});
console.log('parent-resolution');fs.rmSync(dir,{recursive:true,force:true});
"#,
    );
}

#[test]
fn node_entry_resolution_matches_extensionless_files_and_package_directories() {
    let directory = tempfile::tempdir().unwrap();
    std::fs::write(
        directory.path().join("entry.js"),
        "console.log(__filename.slice(__dirname.length+1));",
    )
    .unwrap();
    std::fs::create_dir(directory.path().join("package")).unwrap();
    std::fs::write(
        directory.path().join("package/package.json"),
        r#"{"main":"main.cjs"}"#,
    )
    .unwrap();
    std::fs::write(
        directory.path().join("package/main.cjs"),
        "console.log(__filename.slice(__dirname.length+1));",
    )
    .unwrap();
    for entry in ["entry", "package"] {
        compare_node_command(
            |command| {
                command.current_dir(directory.path()).arg(entry);
            },
            Duration::from_secs(5),
        );
    }
}

#[test]
fn node_modules_bounds_package_scope_without_hiding_local_package_types() {
    let directory = tempfile::tempdir().unwrap();
    std::fs::write(
        directory.path().join("package.json"),
        r#"{"type":"module"}"#,
    )
    .unwrap();
    for (package_type, expected) in [
        (None, "function\n"),
        (Some("module"), "undefined\n"),
        (Some("commonjs"), "function\n"),
    ] {
        let package = directory.path().join("node_modules/fixture");
        std::fs::create_dir_all(&package).unwrap();
        let manifest = package.join("package.json");
        if let Some(package_type) = package_type {
            std::fs::write(&manifest, format!(r#"{{"type":"{package_type}"}}"#)).unwrap();
        }
        std::fs::write(package.join("entry.js"), "console.log(typeof require)").unwrap();
        let observations = observe_node_pair(
            |command| {
                command
                    .current_dir(directory.path())
                    .arg("node_modules/fixture/entry.js");
            },
            Duration::from_secs(10),
        );
        for result in &observations {
            assert_eq!(result.exit_code, Some(0), "{:?}", result.stderr);
            assert_eq!(result.stdout, expected.as_bytes());
        }
        if manifest.exists() {
            std::fs::remove_file(manifest).unwrap();
        }
    }
}

fn argv(parts: &[&str]) -> Vec<String> {
    parts.iter().map(|part| (*part).to_owned()).collect()
}

fn parse_args_invocations(source: &str) -> Vec<Vec<String>> {
    let write = format!("process.stdout.write({source})");
    let eval_flag = format!("--eval={write}");
    let print_flag = format!("--eval={source}");
    let tail = ["--", "--foo", "--bar"];
    let with_tail = |head: &[&str]| argv(&[head, &tail[..]].concat());
    vec![
        with_tail(&["-e", &write]),
        with_tail(&["--eval", &write]),
        with_tail(&[&eval_flag]),
        with_tail(&["-p", source]),
        with_tail(&["--print", "--eval", source]),
        with_tail(&["--print", &print_flag]),
        with_tail(&["-r", "./preload.cjs", "-e", ""]),
        with_tail(&["-r", "./preload.cjs", "-p", ""]),
        argv(&["entry.cjs", "--foo", "--bar"]),
        argv(&["--", "entry.cjs", "--foo", "--bar"]),
    ]
}

#[test]
fn util_parse_args_default_argv_matches_eval_print_and_file_entry_forms() {
    let directory = tempfile::tempdir().unwrap();
    let source = "JSON.stringify(require('util').parseArgs({strict:false}).values)";
    std::fs::write(
        directory.path().join("entry.cjs"),
        format!("process.stdout.write({source})"),
    )
    .unwrap();
    std::fs::write(
        directory.path().join("preload.cjs"),
        format!("process.stdout.write({source})"),
    )
    .unwrap();
    for args in parse_args_invocations(source) {
        compare_node_command(
            |command| {
                command.current_dir(directory.path()).args(&args);
            },
            Duration::from_secs(10),
        );
    }
}
