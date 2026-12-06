//! VM regressions: numbers and wrapping.

use super::*;

#[test]
fn typed_bitwise_branches_preserve_coercion_and_prefix_effects() {
    for operator in ["&", "|", "^", "<<", ">>", ">>>"] {
        let source = typed_bitwise_branch_source(operator);
        let run = assert_tier_agrees(&source, Tier::Full, Expect::ENGAGED);
        assert_eq!(
            &run.outcome.printed[run.outcome.printed.len() - 5..],
            ["24000", "true", "4001:1", "true", "4002"]
        );
    }
}

#[test]
fn numeric_restart_keeps_original_arguments_and_parent_effects() {
    let source = r#"(function(){
        function fraction(x){for(let k=0;k<1;k=(k+1)|0)x=x+1.5;return x|0;}
        const object={calls:0,leaf:fraction,outer(x){this.calls=this.calls+1;return this.leaf(x);}};
        let sum=0;
        for(let i=0;i<4000;i=(i+1)|0)sum=(sum+object.outer(i===3000?1e100:i))|0;
        globalThis.answer=sum;
        globalThis.calls=object.calls;
    })();"#;
    let program = Engine::specialize(source, "osr-numeric-restart.js").unwrap();
    let mut answers = Vec::new();
    for mode in [
        quench_runtime::ExecutionMode::Interpreted,
        quench_runtime::ExecutionMode::Compiled,
    ] {
        let mut vm = Vm::new(TestHost::default());
        vm.set_execution_mode(mode);
        #[cfg(not(quench_profiled))]
        vm.program_state.programs.enable_js_jit_diagnostics();
        vm.execute(&program).unwrap();
        let global = vm.core.realm.globals;
        let answer = vm.intern_atom("answer");
        let calls = vm.intern_atom("calls");
        answers.push((
            vm.own_property(global, answer).unwrap(),
            vm.own_property(global, calls).unwrap(),
        ));
    }
    assert_eq!(answers[0], answers[1]);
    assert_eq!(
        answers[1],
        (Value::integer(8_002_000 - 3001), Value::integer(4000))
    );
}

#[test]
fn js_error_is_pointer_sized() {
    assert_eq!(size_of::<JsError>(), size_of::<usize>());
}

#[test]
fn a_deletion_keeps_a_shared_shape_until_vacated_slots_outnumber_properties() {
    let source = r#"
      var first = { a: 1, b: 2, c: 3 };
      var second = { a: 4, b: 5, c: 6 };
      delete first.b;
      delete second.b;
      var emptied = { a: 1, b: 2 };
      delete emptied.a;
      delete emptied.b;
      print([first.a + first.c + second.a + second.c, "b" in first, Object.keys(second)].join(" "));
    "#;
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    let program = Engine::specialize(source, "deletion-shapes.js").unwrap();
    vm.execute(&program).unwrap();
    let global = vm.core.realm.globals;
    let shape_of = |vm: &mut Vm, name: &str| {
        let atom = vm.intern_atom(name);
        let object = vm
            .own_property(global, atom)
            .expect("global binding exists");
        vm.object_data(object).expect("object value").shape()
    };
    let (first, second, emptied) = (
        shape_of(&mut vm, "first"),
        shape_of(&mut vm, "second"),
        shape_of(&mut vm, "emptied"),
    );
    // One vacated slot beside two properties: both objects share the deletion's shape.
    assert!(!vm.shape_is_dictionary(first));
    assert_eq!(first, second);
    // Two vacated slots and no property: the object's storage is all holes.
    assert_eq!(
        vm.shape_state.shapes[emptied as usize].dictionary_trigger(),
        Some(super::super::DictionaryTrigger::DeletionPattern)
    );
    assert_eq!(output.borrow().as_slice(), ["14 false a,c"]);
}

#[test]
fn dynamic_function_canonical_source_and_wrapper_origins_match_in_both_modes() {
    let source = r#"
Error.prepareStackTrace=(_,frames)=>frames;
const fn=Function(' \n return new Error().stack[0];\n '),frame=fn();
if(frame.getLineNumber()!==4||frame.getColumnNumber()!==9)throw Error('body position');
if(fn.toString()!=='function anonymous(\n) {\n \n return new Error().stack[0];\n \n}')throw Error('body source');
const parameter=Function('p = new Error().stack[0]','return p;')();
if(parameter.getLineNumber()!==1||parameter.getColumnNumber()!==25)throw Error('parameter position');
if(Function('return typeof anonymous')()!=='undefined')throw Error('synthetic self binding');
if(Function('anonymous=17','return anonymous')()!==17)throw Error('parameter shadow');
let threw=false;try{Function('"use strict";return anonymous')()}catch(error){threw=error instanceof ReferenceError}
if(!threw)throw Error('strict synthetic self binding');
"#;
    for program in [
        Engine::compile(quench_runtime::ExecutionRequest {
            source,
            name: "dynamic-function-source.js",
            kind: quench_runtime::SourceKind::Script,
        })
        .unwrap(),
        Engine::specialize(source, "dynamic-function-source.js").unwrap(),
    ] {
        Vm::new(TestHost::default()).execute(&program).unwrap();
    }
}

fn source_literal_of_json_parse_values_follow_layouts_strings_numbers_and_depth() -> &'static str {
    let source = r##"
const out = [];
const keys = (text) => JSON.parse(text).map((o) => Object.keys(o).join('|') + '=' + Object.values(o).join('|')).join(' ');
out.push(keys('[{"ab":1},{"abc":2},{"ab":3},{"a":4},{"abc":5,"ab":6}]'));
out.push(keys('[{"a\\"b":1},{"a\\"b":2},{"a\\\\b":3},{"\\u0061":5},{"a":6},{"\\u0061":7}]'));
out.push(keys('[{"x":1,"y":2},{"x":1,"z":3},{"x":1,"y":4},{"y":1,"x":2},{"x":0}]'));
out.push(keys('[{"a":1,"b":2},{"a":1,"b":2,"a":3},{"a":1,"b":2},{"b":1,"a":2,"b":3,"c":4}]'));
out.push(keys('[{"":1},{"":2,"a":3},{"é":4},{"é":5,"k":6}]'));
out.push(keys('[{"b":1,"2":2,"a":3,"1":4},{"b":1,"2":2,"a":3,"1":4}]'));
out.push(keys('[{"p":1,"q":2},{"p":3},{"q":4,"p":5}]'));
const nested = JSON.parse('{"list":[{"id":1,"tags":["a","b"]},{"id":2,"tags":[]},{"tags":["c"],"id":3}]}');
out.push(nested.list.map((o) => Object.keys(o).join()).join(' '));
const proto = JSON.parse('[{"__proto__":{"x":1},"a":2},{"__proto__":null}]');
out.push(proto.map((o) => Object.keys(o).join() + ':' + (Object.getPrototypeOf(o) === Object.prototype) + ':' + o.x).join(' '));
const strings = JSON.parse('["same","same","other","","","https://example.org/a/very/long/repeated/string","https://example.org/a/very/long/repeated/string","x\\ny","x\\ny"]');
out.push(strings.join('|'), strings[0] === strings[1], strings[5] === strings[6]);
const shared = JSON.parse('[[1,2],[1,2],{"a":1},{"a":1}]');
shared[0].push(3); shared[2].b = 2; delete shared[3].a;
out.push(JSON.stringify(shared));
out.push(JSON.parse('"\\ud83d\\ude00\\ud800x\\udc00\\u00e9\\/\\b\\f\\n\\r\\t"').split('').map((c) => c.charCodeAt(0).toString(16)).join(','));
out.push(JSON.parse('"\ud800"').charCodeAt(0), JSON.parse('{"é":"ü€😀"}')['é']);
out.push(JSON.parse('[0,-0,1.0,-1.5e-3,1e400,-1e400,9007199254740993,123456789012345678e-5,5e-324,0.1,1e22,1e23,2147483648,-2147483649]').map((n) => (Object.is(n, -0) ? '-0' : String(n))).join(','));
let deep = '';
for (let i = 0; i < 100000; i++) deep += '[';
for (let i = 0; i < 100000; i++) deep += ']';
let value = JSON.parse(deep), depth = 0;
while (value.length) { value = value[0]; depth++; }
out.push(depth);
deep = '';
for (let i = 0; i < 20000; i++) deep += '{"a":';
deep += 'null';
for (let i = 0; i < 20000; i++) deep += '}';
value = JSON.parse(deep); depth = 0;
while (value !== null) { value = value.a; depth++; }
out.push(depth);
print(JSON.stringify(out));
"##;
    source
}

#[test]
fn json_parse_values_follow_layouts_strings_numbers_and_depth() {
    // Keys the parse predicts from earlier objects (prefixes, escapes, alternation, repeats,
    // index keys) build the layouts Node does; repeated strings stay equal values while
    // containers stay distinct; numbers round as Node's; nesting is bounded by memory only.
    let source = source_literal_of_json_parse_values_follow_layouts_strings_numbers_and_depth();
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    vm.execute(
        &Engine::specialize(
            source,
            "json_parse_values_follow_layouts_strings_numbers_and_depth.js",
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(
        output.borrow().as_slice(),
        [
            r##"["ab=1 abc=2 ab=3 a=4 abc|ab=5|6","a\"b=1 a\"b=2 a\\b=3 a=5 a=6 a=7","x|y=1|2 x|z=1|3 x|y=1|4 y|x=1|2 x=0","a|b=1|2 a|b=3|2 a|b=1|2 b|a|c=3|2|4","=1 |a=2|3 é=4 é|k=5|6","1|2|b|a=4|2|1|3 1|2|b|a=4|2|1|3","p|q=1|2 p=3 q|p=4|5","id,tags id,tags tags,id","__proto__,a:true:undefined __proto__:true:undefined","same|same|other|||https://example.org/a/very/long/repeated/string|https://example.org/a/very/long/repeated/string|x\ny|x\ny",true,true,"[[1,2,3],[1,2],{\"a\":1,\"b\":2},{}]","d83d,de00,d800,78,dc00,e9,2f,8,c,a,d,9",55296,"ü€😀","0,-0,1,-0.0015,Infinity,-Infinity,9007199254740992,1234567890123.4568,5e-324,0.1,1e+22,1e+23,2147483648,-2147483649",99999,20000]"##
        ]
    );
}

/// The branch-table program for one bitwise `operator`.
fn typed_bitwise_branch_source(operator: &str) -> String {
    format!(
        r#"
            function step(state, value, shift) {{
                state.writes = (state.writes + 1) | 0;
                if (value {operator} shift) state.hits = (state.hits + 1) | 0;
            }}
            function run(value, shift) {{
                const state = {{ writes: 0, hits: 0 }};
                for (let i = 0; i < 4000; i++) step(state, value, shift);
                return state.writes + ':' + state.hits;
            }}
            let calls = 0;
            const object = {{ valueOf() {{ calls++; return 7; }} }};
            for (const value of [0, -1, 7, 2147483648, 4294967296, 1.5, -0,
                    NaN, Infinity, 1e100, '7', null, undefined, object]) {{
                for (const shift of [0, 1, 31, 32, -1, 1.5]) print(run(value, shift));
            }}
            print(calls);
            const marker = {{}};
            let writes = 0, coercions = 0;
            function throws(value) {{
                for (let i = 0; i < 4000; i++) {{
                    writes++;
                    if (value {operator} 1) continue;
                }}
            }}
            throws(7);
            try {{ throws({{ valueOf() {{ coercions++; throw marker; }} }}); }}
            catch (error) {{ print(error === marker); }}
            print(writes + ':' + coercions);
            try {{ throws(7n); }} catch (error) {{ print(error instanceof TypeError); }}
            print(writes);
        "#
    )
}
