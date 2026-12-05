//! Embedding API regressions: modules.

use super::*;

const SOURCE_TEXT_IMPORT_SOURCE: &str = r#"async function checkSources(){
  globalThis.qq_source_runs=0;globalThis.qq_bad_runs=0;globalThis.qq_effect_runs=0;
  var leaf='./task20-module-source-fixtures/leaf.mjs', reasons=[];
  for(var i=0;i<2;i++){var promise=import.source(leaf);print(promise instanceof Promise);try{await promise;print(false);}catch(e){$262.gc();print(e instanceof SyntaxError);reasons.push(e);}}
  print(reasons[0]!==reasons[1]);print(qq_source_runs===0);
  for(var file of ['bad','mixed','parent','reexport']){
    var path='./task20-module-source-fixtures/'+file+'.mjs', first;
    try{await import(path);print(false);}catch(e){$262.gc();print(e instanceof SyntaxError);first=e;}
    try{await import(path);print(false);}catch(e){print(e!==first);}
    print(qq_source_runs===0 && qq_bad_runs===0 && qq_effect_runs===0);
  }
  var effect=await import('./task20-module-source-fixtures/effect.mjs');print(effect.value===43 && qq_effect_runs===1);
  var ns=await import(leaf);print(ns.answer===42 && qq_source_runs===1);ns.bump();print(ns.answer===43);print(await import(leaf)===ns);
  try{await import.source(leaf);print(false);}catch(e){print(e instanceof SyntaxError);}print(qq_source_runs===1);
  var events=[], specifier={toString(){events.push('specifier');$262.gc();return leaf;}};
  try{await import.source(specifier);print(false);}catch(e){print(e instanceof SyntaxError);}print(events.join('|')==='specifier');
  var reason={};try{await import.source({toString(){throw reason;}});print(false);}catch(e){print(e===reason);}
  var proto=$262.AbstractModuleSource.prototype, getter=Object.getOwnPropertyDescriptor(proto,Symbol.toStringTag).get;
  for(var value of [undefined,null,1,{},Object.create(proto)])print(getter.call(value)===undefined);
}
checkSources().then(()=>print('done'),e=>{print('unexpected');print(e);});
"#;

#[test]
fn regression_source_text_modules_reject_source_imports_before_execution() {
    let source = SOURCE_TEXT_IMPORT_SOURCE;
    const MODULES: &[(&str, &str)] = &[
        (
            "bad.mjs",
            "import source x from './leaf.mjs';globalThis.qq_bad_runs++;\n",
        ),
        (
            "effect.mjs",
            "globalThis.qq_effect_runs++;export const value=43;\n",
        ),
        (
            "leaf.mjs",
            "globalThis.qq_source_runs++;export let answer=42;export function bump(){answer++;}\n",
        ),
        (
            "mixed.mjs",
            "import './effect.mjs';import source x from './leaf.mjs';globalThis.qq_bad_runs++;\n",
        ),
        (
            "parent.mjs",
            "import './bad.mjs';globalThis.qq_bad_runs++;\n",
        ),
        (
            "reexport.mjs",
            "import source x from './leaf.mjs';export {x};\n",
        ),
    ];
    let modules = |host: TestHost| {
        host.with_modules(
            |specifier: &str| -> Result<Option<quench_runtime::ModuleSource>, quench_runtime::ModuleLoadError> {
                let file = specifier.rsplit('/').next().unwrap();
                Ok(MODULES
                    .iter()
                    .find(|(name, _)| *name == file)
                    .map(|(_, source)| {
                        quench_runtime::host::ModuleSource::text(
                            format!("task20-module-source-fixtures/{file}"),
                            *source,
                        )
                    }))
            },
        )
    };
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        let program = compile(source, "module-source-probe.js").unwrap();
        let path =
            std::env::temp_dir().join(format!("quench-module-source-{}", std::process::id()));
        program.write_binary(&path).unwrap();
        let decoded = ResidualProgram::read_binary(&path).unwrap();
        std::fs::remove_file(path).unwrap();
        for program in [program, decoded] {
            let host = TestHost::default().with_test262();
            let output = host.clone();
            let mut runtime = Runtime::new(modules(host));
            runtime.execute(&program).unwrap();
            let mut expected = vec!["true"; 32];
            expected.push("done");
            assert_eq!(output.lines().as_slice(), expected.as_slice());
        }
    }
    for compile in [
        Engine::specialize_module as fn(&str, &str) -> _,
        Engine::specialize_module_unspecialized,
    ] {
        let program = compile(
            "import source x from './task20-module-source-fixtures/leaf.mjs';print('unexpected root execution');",
            "module-source-root.mjs",
        ).unwrap();
        let path =
            std::env::temp_dir().join(format!("quench-module-source-root-{}", std::process::id()));
        program.write_binary(&path).unwrap();
        let decoded = ResidualProgram::read_binary(&path).unwrap();
        std::fs::remove_file(path).unwrap();
        for program in [program, decoded] {
            let host = TestHost::default().with_test262();
            let output = host.clone();
            let mut runtime = Runtime::new(modules(host));
            let error = runtime.execute(&program).unwrap_err();
            assert!(
                runtime
                    .format_error(&program, &error)
                    .starts_with("SyntaxError:")
            );
            assert!(output.lines().is_empty());
        }
    }
}

#[test]
fn regression_cyclic_modules_link_hoists_namespaces_aliases_and_typed_imports() {
    const SOURCE: &str = r#"
            import * as a from './a.mjs';
            import * as barrel from './barrel.mjs';
            import { read, early, namespace, config as reexportedConfig } from './b.mjs';
            import config from './config.json' with { type: 'json' };
            export function entryHoisted() { return a.value; }
            print(early);
            print(JSON.stringify(globalThis.cycleTrace));
            print(read());
            print(namespace === a && barrel.namespace === a);
            print(barrel.alias === a.hoisted && barrel.hoisted === a.hoisted);
            print(reexportedConfig === config && config.answer === 42);
            a.bump();
            print(a.value + ':' + barrel.value + ':' + read());
            print(Object.getOwnPropertyDescriptor(barrel, 'value').value);
            import('./a.mjs').then(namespace => print(namespace === a));
            (async () => {
                for (const name of ['missing-export', 'syntax-failure']) {
                    const failures = await Promise.allSettled([
                        import('./' + name + '.mjs'), import('./' + name + '.mjs')
                    ]);
                    print(failures.every(result => result.status === 'rejected'
                        && result.reason instanceof SyntaxError)
                        && failures[0].reason !== failures[1].reason);
                }
                const failures = await Promise.allSettled([
                    import('./evaluation-failure.mjs'), import('./evaluation-failure.mjs')
                ]);
                print(failures[0].reason === failures[1].reason && evaluationEffects === 1);
                const effect = await import('./effect.mjs');
                print(effect.value === 43 && failureEffects === 1);
            })();
        "#;
    const MODULES: &[(&str, &str)] = &[
        ("entry.mjs", SOURCE),
        (
            "a.mjs",
            include_str!("../../../../../../tests/npm-top300/regressions/esm-graph/a.mjs"),
        ),
        (
            "b.mjs",
            include_str!("../../../../../../tests/npm-top300/regressions/esm-graph/b.mjs"),
        ),
        (
            "alias.mjs",
            include_str!("../../../../../../tests/npm-top300/regressions/esm-graph/alias.mjs"),
        ),
        (
            "barrel.mjs",
            include_str!("../../../../../../tests/npm-top300/regressions/esm-graph/barrel.mjs"),
        ),
        (
            "config.json",
            include_str!("../../../../../../tests/npm-top300/regressions/esm-graph/config.json"),
        ),
        (
            "missing-export.mjs",
            "import { missing } from './effect.mjs';",
        ),
        ("syntax-failure.mjs", "export const = 1;"),
        (
            "evaluation-failure.mjs",
            "globalThis.evaluationEffects = (globalThis.evaluationEffects || 0) + 1; throw new Error('evaluation');",
        ),
        (
            "effect.mjs",
            "globalThis.failureEffects = (globalThis.failureEffects || 0) + 1; export const value = 43;",
        ),
    ];
    let modules = |host: TestHost| {
        host.without_globals().with_modules(
            |specifier: &str| -> Result<Option<quench_runtime::ModuleSource>, quench_runtime::ModuleLoadError> {
                let name = specifier.rsplit('/').next().unwrap();
                Ok(MODULES
                    .iter()
                    .find(|(candidate, _)| *candidate == name)
                    .map(|(_, source)| {
                        quench_runtime::ModuleSource::text(format!("cyclic-module-graph/{name}"), *source)
                    }))
            },
        )
    };
    for compile in [
        Engine::specialize_module as fn(&str, &str) -> _,
        Engine::specialize_module_unspecialized,
    ] {
        let view = TestHost::default().with_test262();
        let mut runtime = Runtime::new(modules(view.clone()));
        let program = compile(SOURCE, "cyclic-module-graph/entry.mjs").unwrap();
        runtime.execute(&program).unwrap();
        assert_eq!(
            view.lines().as_slice(),
            &[
                "true",
                "[\"b\",\"a\"]",
                "1",
                "true",
                "true",
                "true",
                "2:2:2",
                "2",
                "true",
                "true",
                "true",
                "true",
                "true"
            ]
        );
    }
}

const EARLY_ERROR_SOURCE: &str = r#"
            (async () => {
                const messages = [];
                for (const name of ['top-level', 'function-body']) {
                    try { await import('./' + name + '.mjs'); } catch (error) {
                        messages.push(error instanceof SyntaxError ? error.message : String(error));
                    }
                }
                print(messages.length === 2 && messages[0] === messages[1]);
                print(messages[1].includes('already been declared'));
            })();
        "#;
const EARLY_ERROR_MODULES: &[(&str, &str)] = &[
    ("top-level.mjs", "let value = 1; let value = 2;"),
    (
        "function-body.mjs",
        "export function read() { let value = 1; let value = 2; return value; }",
    ),
];

#[test]
fn regression_module_early_error_in_a_function_body_reports_as_at_top_level() {
    // A module compiles before it is analyzed, so an early error inside a function body must
    // still be found and reported with the message its top-level twin gets.
    let modules = |host: TestHost| {
        host.without_globals().with_modules(
            |specifier: &str| -> Result<Option<quench_runtime::ModuleSource>, quench_runtime::ModuleLoadError> {
                let name = specifier.rsplit('/').next().unwrap();
                Ok(EARLY_ERROR_MODULES
                    .iter()
                    .find(|(candidate, _)| *candidate == name)
                    .map(|(_, source)| {
                        quench_runtime::ModuleSource::text(format!("early-error-modules/{name}"), *source)
                    }))
            },
        )
    };
    let view = TestHost::default().with_test262();
    let mut runtime = Runtime::new(modules(view.clone()));
    let program =
        Engine::specialize_module(EARLY_ERROR_SOURCE, "early-error-modules/entry.mjs").unwrap();
    runtime.execute(&program).unwrap();
    assert_eq!(view.lines().as_slice(), &["true", "true"]);
}

#[test]
fn regression_linking_leaves_deferred_and_source_requests_unevaluated() {
    const SOURCE: &str = r#"
            import './setup.mjs';
            import defer * as deferred from './deferred.mjs';
            import defer * as cyclic from './deferred-self.mjs';
            import { source } from './source-reexport.mjs';
            import { harness } from './harness-reader.mjs';
            log.push('entry');
            print(deferred.value + cyclic.value);
            print(log.join());
            print(globalThis.selfAccess);
            print(source instanceof $262.AbstractModuleSource);
            print(harness);
        "#;
    const MODULES: &[(&str, &str)] = &[
        ("setup.mjs", "globalThis.log = [];"),
        (
            "deferred.mjs",
            "import './async.mjs'; log.push('deferred'); export const value = 1;",
        ),
        (
            "async.mjs",
            "log.push('async start'); await 0; log.push('async end');",
        ),
        (
            "deferred-self.mjs",
            "import defer * as self from './deferred-self.mjs'; try { self.value; } catch (error) { globalThis.selfAccess = error instanceof TypeError; } export const value = 2;",
        ),
        (
            "source-1.mjs",
            "import source source from '<source>'; export { source };",
        ),
        (
            "source-2.mjs",
            "import source source from '<source>'; export { source };",
        ),
        (
            "source-reexport.mjs",
            "export * from './source-1.mjs'; export * from './source-2.mjs';",
        ),
        (
            "harness-reader.mjs",
            "export const harness = typeof harnessGlobal;",
        ),
    ];
    let modules = |host: TestHost| {
        host
            .with_modules(
                |specifier: &str| -> Result<
                    Option<quench_runtime::ModuleSource>,
                    quench_runtime::ModuleLoadError,
                > {
                    if specifier == "<source>" {
                        return Ok(Some(quench_runtime::ModuleSource::text(specifier, "")));
                    }
                    let name = specifier.rsplit('/').next().unwrap();
                    Ok(MODULES
                        .iter()
                        .find(|(candidate, _)| *candidate == name)
                        .map(|(_, source)| {
                            quench_runtime::ModuleSource::text(
                                format!("deferred-module-graph/{name}"),
                                *source,
                            )
                        }))
                },
            )
            .with_module_sources(|module: &quench_runtime::ModuleSource| module.name == "<source>")
    };
    for compile in [
        Engine::specialize_module as fn(&str, &str) -> _,
        Engine::specialize_module_unspecialized,
    ] {
        let view = TestHost::default().with_test262();
        let mut runtime = Runtime::new(modules(view.clone()));
        let program = compile(SOURCE, "deferred-module-graph/entry.mjs").unwrap();
        runtime
            .execute_after_scripts(&[("function harnessGlobal() {}", "harness.js")], &program)
            .unwrap();
        assert_eq!(
            view.lines().as_slice(),
            &[
                "3",
                "async start,async end,entry,deferred",
                "true",
                "true",
                "function"
            ]
        );
    }
}

#[test]
fn regression_integrity_namespace_records_preserve_live_exports() {
    const SOURCE: &str = r#"
            import * as ns from './integrity-dependency.mjs';
            var poison = Object.create(null);
            poison.get = function() {throw 'inherited descriptor getter';};
            poison.configurable = true;
            Object.defineProperty(Object.prototype, 'get', poison);
            print(Object.seal(ns) === ns);
            print(Object.isSealed(ns));
            print(Object.isFrozen(ns));
            try {Object.freeze(ns);}
            catch (error) {print(error instanceof TypeError);}
            delete Object.prototype.get;
            var inherited = Object.create(ns);
            function read(value) {return value.answer;}
            function call(value) {return value.method();}
            for (var index = 0; index < 5; index++) {read(ns); read(inherited); call(ns); call(inherited);}
            print(ns.answer);
            ns.change();
            print(ns.answer);
            print(read(ns)); print(read(inherited));
            print(call(ns)); print(call(inherited));
            print(Object.defineProperty(ns, 'answer', {value:43}) === ns);
            print(Reflect.defineProperty(ns, 'answer', {value:42}));
            print(Object.getOwnPropertyDescriptor(ns, 'answer').value);
            print(Object.getOwnPropertyDescriptor(ns, 'answer').writable);
            print(Object.getOwnPropertyDescriptor(ns, Symbol.toStringTag).writable);
        "#;
    for compile in [
        Engine::specialize_module as fn(&str, &str) -> _,
        Engine::specialize_module_unspecialized,
    ] {
        let view = TestHost::default().with_test262();
        let mut runtime = Runtime::new(modules(view.clone()));
        let program = compile(SOURCE, "integrity-namespace.mjs").unwrap();
        runtime.execute(&program).unwrap();
        assert_eq!(
            view.lines().as_slice(),
            &[
                "true", "true", "false", "true", "42", "43", "43", "43", "44", "44", "true",
                "false", "43", "true", "false"
            ]
        );
    }
}

fn modules(host: TestHost) -> TestHost {
    host.without_globals().with_modules(
        |specifier: &str| -> Result<Option<quench_runtime::ModuleSource>, quench_runtime::ModuleLoadError> {
            assert_eq!(specifier, "./integrity-dependency.mjs");
            Ok(Some(quench_runtime::host::ModuleSource::text(
                "integrity-dependency.mjs",
                DEPENDENCY,
            )))
        },
    )
}

/// The module graph of `regression_namespace_keys_sort_utf16_names_without_array_index_priority`.
const DEPENDENCY: &str = "export let answer = 42; export let method = function() {return answer;}; export function change() {answer = 43; method = function() {return answer + 1;};}";
const NAMESPACE_KEYS_DEPENDENCY: &str = "const value=1; export {value as z,value as '2',value as '10',value as a,value as '\\u{1F600}',value as '\\uE000'};";
const NAMESPACE_KEYS_SOURCE: &str = r#"
            import * as ns from './ordered-namespace.mjs';
            print(JSON.stringify(Object.keys(ns)));
            print(JSON.stringify(Object.getOwnPropertyNames(ns)));
            print(JSON.stringify(Reflect.ownKeys(ns).map(String)));
            var names=[];for(var name in ns) names.push(name);print(JSON.stringify(names));
            print(JSON.stringify(Object.keys({'2':1,z:1,'10':1,a:1})));
        "#;

#[test]
fn regression_namespace_keys_sort_utf16_names_without_array_index_priority() {
    let modules = |host: TestHost| {
        host.without_globals().with_modules(
            |specifier: &str| -> Result<Option<quench_runtime::ModuleSource>, quench_runtime::ModuleLoadError> {
                assert_eq!(specifier, "./ordered-namespace.mjs");
                Ok(Some(quench_runtime::host::ModuleSource::text(
                    "ordered-namespace.mjs",
                    NAMESPACE_KEYS_DEPENDENCY,
                )))
            },
        )
    };
    for compile in [
        Engine::specialize_module as fn(&str, &str) -> _,
        Engine::specialize_module_unspecialized,
    ] {
        let view = TestHost::default().with_test262();
        let mut runtime = Runtime::new(modules(view.clone()));
        let program = compile(NAMESPACE_KEYS_SOURCE, "namespace-order.mjs").unwrap();
        runtime.execute(&program).unwrap();
        assert_eq!(
            view.lines().as_slice(),
            &[
                "[\"10\",\"2\",\"a\",\"z\",\"😀\",\"\u{E000}\"]",
                "[\"10\",\"2\",\"a\",\"z\",\"😀\",\"\u{E000}\"]",
                "[\"10\",\"2\",\"a\",\"z\",\"😀\",\"\u{E000}\",\"Symbol(Symbol.toStringTag)\"]",
                "[\"10\",\"2\",\"a\",\"z\",\"😀\",\"\u{E000}\"]",
                "[\"2\",\"10\",\"z\",\"a\"]",
            ]
        );
    }
}

#[test]
fn module_evaluation_query_follows_execution_gc_and_reinitialization() {
    let mut runtime = Runtime::new(TestHost::default().with_test262());
    let pending = Engine::specialize_module("await new Promise(() => {});", "pending.mjs").unwrap();
    assert!(runtime.module_evaluation_pending(&pending).is_err());
    runtime.execute(&pending).unwrap();
    assert!(runtime.module_evaluation_pending(&pending).unwrap());
    runtime.collect(&pending).unwrap();
    runtime.run_jobs(&pending).unwrap();
    assert!(runtime.module_evaluation_pending(&pending).unwrap());

    let settled = Engine::specialize_module("await Promise.resolve();", "settled.mjs").unwrap();
    runtime.execute(&settled).unwrap();
    assert!(!runtime.module_evaluation_pending(&settled).unwrap());
    assert!(runtime.module_evaluation_pending(&pending).is_err());

    let script = Engine::specialize("0;", "script.js").unwrap();
    runtime.execute(&script).unwrap();
    assert!(!runtime.module_evaluation_pending(&script).unwrap());
    assert!(runtime.module_evaluation_pending(&settled).is_err());
}
