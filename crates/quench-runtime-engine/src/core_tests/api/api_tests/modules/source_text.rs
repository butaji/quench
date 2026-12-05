//! Module source imports: `import source` is rejected before any module executes.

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

const SOURCE_TEXT_IMPORT_MODULES: &[(&str, &str)] = &[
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

/// Writes `program` to a temporary binary and reads back the decoded residual.
fn residual_binary_round_trip(program: &ResidualProgram, stem: &str) -> ResidualProgram {
    let path = std::env::temp_dir().join(format!("{stem}-{}", std::process::id()));
    program.write_binary(&path).unwrap();
    let decoded = ResidualProgram::read_binary(&path).unwrap();
    std::fs::remove_file(path).unwrap();
    decoded
}

fn source_text_import_modules(host: TestHost) -> TestHost {
    host.with_modules(
            |specifier: &str| -> Result<Option<quench_runtime::ModuleSource>, quench_runtime::ModuleLoadError> {
                let file = specifier.rsplit('/').next().unwrap();
                Ok(SOURCE_TEXT_IMPORT_MODULES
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
}

#[test]
fn regression_source_text_modules_reject_source_imports_before_execution() {
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        let program = compile(SOURCE_TEXT_IMPORT_SOURCE, "module-source-probe.js").unwrap();
        let decoded = residual_binary_round_trip(&program, "quench-module-source");
        for program in [program, decoded] {
            let host = TestHost::default().with_test262();
            let output = host.clone();
            let mut runtime = Runtime::new(source_text_import_modules(host));
            runtime.execute(&program).unwrap();
            let mut expected = vec!["true"; 32];
            expected.push("done");
            assert_eq!(output.lines().as_slice(), expected.as_slice());
        }
    }
    assert_root_import_source_rejected();
}

fn assert_root_import_source_rejected() {
    for compile in [
        Engine::specialize_module as fn(&str, &str) -> _,
        Engine::specialize_module_unspecialized,
    ] {
        let program = compile(
            "import source x from './task20-module-source-fixtures/leaf.mjs';print('unexpected root execution');",
            "module-source-root.mjs",
        ).unwrap();
        let decoded = residual_binary_round_trip(&program, "quench-module-source-root");
        for program in [program, decoded] {
            let host = TestHost::default().with_test262();
            let output = host.clone();
            let mut runtime = Runtime::new(source_text_import_modules(host));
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
