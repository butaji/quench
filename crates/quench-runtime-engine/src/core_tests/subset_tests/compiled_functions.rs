//! Language subset tests: compiled functions.

use super::*;

#[test]
fn function_bodies_compiled_more_than_once_compile_from_their_source() {
    // `return a ?? b` compiles `b` once for a null `a` and once for an undefined one: each
    // compilation of the lazily parsed `worker`, at load or in a replay of `reduced`
    // (`disassemble` replays every released function), compiles its own body with `inner`
    // (typescript-lib's `getAssignmentReducedTypeWorker` lost its nested functions to the
    // stand-in).
    let source = "function outer(left) {
        function reduced(left) {
            return left ?? id(function worker() {
                function inner() { return 'inner'; }
                return inner();
            }());
        }
        return reduced(left);
    }
    function id(value) { return value; }
    console.log(outer(null) + ' ' + outer(undefined) + ' ' + outer('left'));";
    assert_eq!(output(source), ["inner inner left"]);
    let listing = Engine::specialize(source, "test.js").unwrap().disassemble();
    let compiled = |name: &str| {
        listing
            .lines()
            .filter(|line| {
                line.starts_with("function ") && line.split_whitespace().nth(2) == Some(name)
            })
            .count()
    };
    assert!(compiled("worker") > 0);
    assert_eq!(compiled("inner"), compiled("worker"), "{listing}");
}

#[test]
fn residual_binary_round_trip_preserves_execution() {
    let path =
        std::env::temp_dir().join(format!("quench-roundtrip-{}.residual", std::process::id()));
    let program = Engine::specialize(
        "print(12345678901234567890n); class C { value = () => eval('C'); } print(new C().value() === C); var optional={x:7,m(){return this.x;}}; print((optional?.m)()); print(delete optional?.x && optional.x===undefined); print(null?.[\"m\"]()); function own() { { let y = 7; return eval('y'); } } print(own()); function scope() { var a=1; with({a:8}) { let a=2; return eval('a+1'); } } print(scope()); function captured() { var f; with({a:8}) { let a=2; f=function(){ return eval('a+1'); }; } return f(); } print(captured()); function deletion(){var o={x:8};with(o){let x=2;return delete x;}} print(deletion()); var w={shared:'object'};with(w){print(typeof this.shared);function shared(){return 9;}}print(w.shared);print(shared()); function skipped(){switch(1){case 2:function f(){return 2;}}return typeof f;}print(skipped()); function caught(){var result;try{throw 8;}catch(x){eval('var x=42');result=x;}return [result,typeof x];}print(JSON.stringify(caught())); function recreated(){eval('delete q;{function q(){return 42}}');return q();}print(recreated()); function collision(){eval('{function q(){return 42}}');const q=9;return q;}print(collision());",
        "roundtrip.js",
    ).unwrap();
    assert!(program.disassemble().contains("StoreVarBinding"));
    program.write_binary(&path).unwrap();
    let decoded = quench_runtime::ResidualProgram::read_binary(&path).unwrap();
    std::fs::remove_file(path).unwrap();
    let host = TestHost::default();
    let view = host.clone();
    Runtime::new(host).execute(&decoded).unwrap();
    assert_eq!(
        view.lines().clone(),
        [
            "12345678901234567890",
            "true",
            "7",
            "true",
            "undefined",
            "7",
            "3",
            "3",
            "false",
            "undefined",
            "object",
            "9",
            "undefined",
            "[42,\"undefined\"]",
            "42",
            "9"
        ]
    );
}

#[test]
fn returned_superinstruction_object_preserves_value() {
    let source = r#"
      function build(key) { return { items: [1, 2], text: key + 1 + 2 }; }
      var value = build(3);
      print(value.items[1]); print(value.text);
    "#;
    let program = Engine::specialize(source, "super-return.js").unwrap();
    assert!(!program.disassemble().contains("SuperConstArrayObject2"));
    assert_eq!(output(source), ["2", "6"]);
}

#[test]
fn native_stack_scopes_are_ordered_truthful_and_unwind_safe() {
    let program = Engine::specialize(
        "Error.prepareStackTrace = (error, sites) => JSON.stringify(sites.map(site => [site.getFunctionName(), site.isNative(), site.getFileName(), site.getLineNumber(), site.getColumnNumber()])); function capture() { const error = new Error('scope'); return error.stack; }",
        "native-stack.js",
    ).unwrap();
    let mut runtime = Runtime::new(TestHost::default());
    runtime.execute(&program).unwrap();
    let global = runtime.global_root().unwrap();
    let key = runtime.string_rooted("capture");
    let capture = runtime.get_property_rooted(global, key).unwrap();
    let undefined = runtime.root(quench_runtime::Value::UNDEFINED);
    let result = runtime
        .with_native_stack_frame("outer", |runtime| {
            runtime.with_native_stack_frame("inner", |runtime| {
                runtime.call_rooted(capture, undefined, &[])
            })
        })
        .unwrap();
    let text = runtime.string_text_rooted(result).unwrap().unwrap();
    assert!(
        text.ends_with("[\"inner\",true,null,null,null],[\"outer\",true,null,null,null]]"),
        "{text}"
    );
    runtime.release_root(result);
    let panic = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        runtime.with_native_stack_frame("panicking", |_| panic!("native scope unwind"));
    }));
    assert!(panic.is_err());
    let result = runtime.call_rooted(capture, undefined, &[]).unwrap();
    let text = runtime.string_text_rooted(result).unwrap().unwrap();
    assert!(!text.contains("outer") && !text.contains("inner") && !text.contains("panicking"));
    runtime.release_root(result);
    runtime.release_root(capture);
    runtime.release_root(undefined);
    runtime.release_root(key);
    runtime.release_root(global);
}

#[test]
fn throw_preserves_identity_without_hooks_and_retains_source_through_binary() {
    const SOURCE: &str = "let touches=0;\nconst marker={get message(){touches++;throw 1},toString(){touches++;throw 2}};\nfunction handled(){throw marker}\ntry{handled()}catch(error){if(error!==marker||touches!==0)throw 'wrong throw effects'}\nfunction escaping(){\n  throw new Error('snapshot');\n}\nescaping();";
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        let program = compile(SOURCE, "throw-snapshot.js").unwrap();
        let mut runtime = Runtime::new(TestHost::default());
        let error = runtime.execute(&program).unwrap_err();
        let (file, line, column, text) = error.source_location().expect("escaping throw location");
        assert_eq!(
            (file, line, text),
            (
                "throw-snapshot.js",
                6,
                Some("  throw new Error('snapshot');")
            )
        );
        assert!(column > 0 && column as usize <= text.unwrap().encode_utf16().count() + 1);
        let expected = (file.to_owned(), line, column, text.map(str::to_owned));
        let path =
            std::env::temp_dir().join(format!("quench-throw-snapshot-{}.qbc", std::process::id()));
        program.write_binary(&path).unwrap();
        let restored = quench_runtime::ResidualProgram::read_binary(&path).unwrap();
        std::fs::remove_file(path).unwrap();
        let error = runtime.execute(&restored).unwrap_err();
        let (file, line, column, text) = error.source_location().unwrap();
        assert_eq!(
            (file.to_owned(), line, column, text.map(str::to_owned)),
            expected
        );
    }
}
