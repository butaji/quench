//! Embedding API regressions: descriptors.

use super::*;

#[test]
fn regression_object_literal_prototype_mutation_follows_oxc_property_kind() {
    let source = r#"var __proto__='shorthand';
var values=[{__proto__(){}},{'__proto__'(){}},{*__proto__(){}},{async __proto__(){}},{async *__proto__(){}},{['__proto__'](){}},{*['__proto__'](){}},{__proto__},{['__proto__']:null},{__proto__:null},{'__proto__':null},{__proto__:17}];
for(var i=0;i<values.length;i++){var o=values[i],own=i<9;print(Object.getPrototypeOf(o)===(i===9 || i===10?null:Object.prototype) && Object.hasOwn(o,'__proto__')===own);}
for(var i=0;i<7;i++){var f=values[i].__proto__,d=Object.getOwnPropertyDescriptor(values[i],'__proto__');print(f.name==='__proto__' && d.writable && d.enumerable && d.configurable);try{new f;print(false);}catch(e){print(e instanceof TypeError);}}
var o={__proto__:null,__proto__(){return 13;},extra:17};print(Object.getPrototypeOf(o)===null && o.__proto__()===13 && o.extra===17);
var o={__proto__(){return 19;},__proto__:null};print(Object.getPrototypeOf(o)===null && o.__proto__()===19);
var o={get __proto__(){return 23;},set __proto__(v){this.value=v;},__proto__:null};var d=Object.getOwnPropertyDescriptor(o,'__proto__');o.__proto__=29;print(Object.getPrototypeOf(o)===null && o.__proto__===23 && o.value===29 && typeof d.get==='function' && typeof d.set==='function');
var o={['__proto__']:null,extra:17};print(Object.getPrototypeOf(o)===Object.prototype && Object.hasOwn(o,'__proto__') && o.__proto__===null && o.extra===17);
var o={__proto__,extra:19};print(Object.getPrototypeOf(o)===Object.prototype && o.__proto__==='shorthand' && o.extra===19);
var prototype={value:31}, o={__proto__:prototype,__proto__(){return super.value;}};print(o.__proto__()===31 && Object.getPrototypeOf(o)===prototype);Object.setPrototypeOf(o,{value:37});print(o.__proto__()===37);
var log=[],key={toString(){log.push('key');$262.gc();return '__proto__';}};var o={[key]:(log.push('value'),$262.gc(),41),__proto__:(log.push('prototype'),null)};print(log.join('|')==='key|value|prototype' && o.__proto__===41 && Object.getPrototypeOf(o)===null);
var o={...{['__proto__']:43}};print(Object.getPrototypeOf(o)===Object.prototype && o.__proto__===43 && Object.hasOwn(o,'__proto__'));
var o=JSON.parse('{"__proto__":47}');print(Object.getPrototypeOf(o)===Object.prototype && o.__proto__===47);
for(var source of ['({__proto__(){return 53;},__proto__:null})','({__proto__:null,*__proto__(){yield 59;}})']){var o=eval(source),f=Function('return '+source)();print(Object.getPrototypeOf(o)===null && Object.getPrototypeOf(f)===null && Object.hasOwn(o,'__proto__') && Object.hasOwn(f,'__proto__'));}
try{Function('return {__proto__:null,"__proto__":null}');print(false);}catch(e){print(e instanceof SyntaxError);}
"#;
    assert_output_in_program_forms(source, "object-proto.js", &["true"; 39]);
}

const DEFINITION_MODES_SOURCE: &str = r#"
            var calls = 0, savedDefine = Object.defineProperty;
            Object.defineProperty = function() {calls++; throw 'guest define';};
            var instance, literal;
            try {
                class Encoded {
                    #privateMethod() {return 41;}
                    method() {return this.#privateMethod() + 1;}
                    get value() {return this.stored;}
                    set value(next) {this.stored = next;}
                }
                instance = new Encoded(); instance.value = 43;
                literal = {get value() {return this.stored;}, set value(next) {this.stored = next;}};
                literal.value = 44;
            } finally {Object.defineProperty = savedDefine;}
            print(calls); print(instance.method()); print(instance.value); print(literal.value);
            var prototype = Object.getPrototypeOf(instance);
            var method = Object.getOwnPropertyDescriptor(prototype,'method');
            var accessor = Object.getOwnPropertyDescriptor(prototype,'value');
            var own = Object.getOwnPropertyDescriptor(literal,'value');
            print(method.writable); print(method.enumerable); print(method.configurable);
            print(typeof accessor.get); print(typeof accessor.set); print(accessor.enumerable);
            print(typeof own.get); print(typeof own.set); print(own.enumerable);
        "#;

#[test]
fn regression_definition_modes_execute_after_residual_round_trip() {
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        let program = compile(DEFINITION_MODES_SOURCE, "definition-modes.js").unwrap();
        let path =
            std::env::temp_dir().join(format!("quench-definition-modes-{}", std::process::id()));
        program.write_binary(&path).unwrap();
        let decoded = ResidualProgram::read_binary(&path);
        std::fs::remove_file(path).unwrap();
        let decoded = decoded.unwrap();
        let host = TestHost::default().with_test262();
        let output = host.clone();
        let mut runtime = Runtime::new(host);
        runtime.execute(&decoded).unwrap();
        assert_eq!(
            output.lines().as_slice(),
            &[
                "0", "42", "43", "44", "true", "false", "true", "function", "function", "false",
                "function", "function", "true"
            ]
        );
    }
}

const EVAL_GLOBAL_BINDINGS_SOURCE: &str = r#"
            var initial;
            var x = 23;
            eval('initial = x; var x = 45;');
            print(initial);
            print(x);
            var descriptor = Object.getOwnPropertyDescriptor(this, 'x');
            print(descriptor.value);
            print(descriptor.writable);
            print(descriptor.enumerable);
            print(descriptor.configurable);
            var reads = 0;
            var writes = 0;
            eval('var visible = 1; Object.defineProperty(this, "visible", {get: function() { reads++; return 71; }, set: function(v) { writes = v; }}); print(visible); visible = 12; print(writes); print(visible);');
            print(reads);
            var frozen = 2;
            Object.defineProperty(this, 'frozen', {writable: false});
            frozen = 5;
            print(frozen);
            print(eval('frozen'));
            try { eval('"use strict"; frozen = 7;'); }
            catch (error) { print(error.name); }
"#;

const EVAL_GLOBAL_BINDINGS_OUTPUT: &[&str] = &[
    "23",
    "45",
    "45",
    "true",
    "true",
    "false",
    "71",
    "12",
    "71",
    "2",
    "2",
    "2",
    "TypeError",
];

#[test]
fn regression_eval_global_bindings_follow_property_descriptors() {
    assert_output_in_execution_modes(EVAL_GLOBAL_BINDINGS_SOURCE, EVAL_GLOBAL_BINDINGS_OUTPUT);
}

