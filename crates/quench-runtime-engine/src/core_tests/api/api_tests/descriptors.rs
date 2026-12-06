//! Embedding API regressions: descriptors.

use super::*;

#[test]
fn regression_strict_assignment_checks_distinguish_bindings_and_properties() {
    assert_output_in_execution_modes(
        r#"
            for (var source of [
                'eval = 1;', 'eval++;', '++arguments;',
                '\\u0065val = 1;', '({ value: eval } = { value: 1 });'
            ]) {
                try {
                    eval("'use strict'; " + source);
                    print(false);
                } catch (error) {
                    print(error instanceof SyntaxError);
                }
            }
            print(eval("'use strict'; ({ eval: 1, arguments: 2 }).eval"));
            print(eval("'use strict'; /eval=/.source"));
            "#,
        &["true", "true", "true", "true", "true", "1", "eval="],
    );
}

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
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        let program = compile(source, "object-proto.js").unwrap();
        let path = std::env::temp_dir().join(format!("quench-object-proto-{}", std::process::id()));
        program.write_binary(&path).unwrap();
        let decoded = ResidualProgram::read_binary(&path).unwrap();
        std::fs::remove_file(path).unwrap();
        for program in [program, decoded] {
            let host = TestHost::default().with_test262();
            let output = host.clone();
            let mut runtime = Runtime::new(host);
            runtime.execute(&program).unwrap();
            assert_eq!(output.lines().as_slice(), &["true"; 39]);
        }
    }
}

#[test]
fn regression_restricted_function_caller_uses_property_authority() {
    assert_output_in_execution_modes(
        r#"
            function throws(read) { try { read(); print(false); } catch(e) { print(e instanceof TypeError); } }
            var object = {method() {}, get value() {}, set value(x) {}, async asyncMethod() {}, *generatorMethod() {}};
            var descriptor = Object.getOwnPropertyDescriptor(object, 'value');
            var functions = [object.method, descriptor.get, descriptor.set, object.asyncMethod, object.generatorMethod,
              () => {}, async function() {}, function*() {}, class {}, function() {}.bind(),
              Function, Array, Function.prototype.bind, Object.getOwnPropertyDescriptor];
            for (var f of functions) { throws(() => f.caller); throws(() => f.arguments); }
            var home = object.method;
            Object.setPrototypeOf(home, {get caller() { print(this === home); return 7; }});
            print(home.caller);
            var native = Object.getOwnPropertyDescriptor;
            Object.setPrototypeOf(native, {caller: 11}); print(native.caller);
            Object.defineProperty(object.generatorMethod, 'caller', {value: 13}); print(object.generatorMethod.caller);
            "#,
        &[
            "true", "true", "true", "true", "true", "true", "true", "true", "true", "true", "true",
            "true", "true", "true", "true", "true", "true", "true", "true", "true", "true", "true",
            "true", "true", "true", "true", "true", "true", "true", "7", "11", "13",
        ],
    );
}

#[test]
fn regression_descriptor_validation_stops_before_setter_lookup() {
    assert_output_in_execution_modes(
        r#"
            for (var define of [Object.defineProperty, Reflect.defineProperty]) {
                var reads = 0;
                try {define({}, 'answer', {get get() {$262.gc(); return 1;},
                    get set() {reads++; $262.gc(); throw {kind:'setter'};}});}
                catch (error) {print(error instanceof TypeError);}
                print(reads);
            }
            var reads = 0;
            try {Reflect.defineProperty(1, {[Symbol.toPrimitive]() {reads++; throw 'key';}}, {});}
            catch (error) {print(error instanceof TypeError);}
            print(reads);
            "#,
        &["true", "0", "true", "0", "true", "0"],
    );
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

#[test]
fn regression_define_properties_collects_before_applying() {
    assert_output_in_execution_modes(
        r#"
            var target = {}, calls = 0;
            var proxy = new Proxy(target, {defineProperty() {calls++; return true;}});
            try {Object.defineProperties(proxy, {first:{value:1}, second:{get:1}});}
            catch (error) {print(error instanceof TypeError);}
            print(calls); print(Object.keys(target).length);
            var events = [];
            var input = {
                get first() {events.push('get-first'); return {get value() {events.push('value-first'); $262.gc(); return {rank:42};}, configurable:true};},
                get second() {events.push('get-second'); $262.gc(); return {get value() {events.push('value-second'); return 43;}, configurable:true};}
            };
            target = {};
            proxy = new Proxy(target, {defineProperty(object,key,descriptor) {
                events.push('define-' + key); $262.gc(); return Reflect.defineProperty(object,key,descriptor);
            }});
            print(Object.defineProperties(proxy,input) === proxy);
            print(events.join(',')); print(target.first.rank); print(target.second);
            "#,
        &[
            "true",
            "0",
            "0",
            "true",
            "get-first,value-first,get-second,value-second,define-first,define-second",
            "42",
            "43",
        ],
    );
}

#[test]
fn regression_for_in_preserves_collecting_key_snapshots() {
    assert_output_in_execution_modes(
        r#"
            function source() {return new Proxy({first:1,later:2}, {
                getOwnPropertyDescriptor(object,key) {$262.gc();return Reflect.getOwnPropertyDescriptor(object,key);},
                getPrototypeOf() {$262.gc();return new Proxy({inherited:3}, {
                    getOwnPropertyDescriptor(object,key) {$262.gc();return Reflect.getOwnPropertyDescriptor(object,key);},
                    getPrototypeOf() {$262.gc();return null;}
                });}
            });}
            var keys=[];for(var key in source()) {$262.gc();keys.push(key);}print(keys.join(','));
            var object=Object.create({hidden:1,inherited:2});
            Object.defineProperty(object,'hidden',{value:3,enumerable:false});object.first=4;
            keys=[];for(var key in object) {keys.push(key);}print(keys.join(','));
            keys=[];for(var key in 'ab') {keys.push(key);}print(keys.join(','));
            keys=[];for(var key in null) {keys.push(key);}for(var key in undefined) {keys.push(key);}print(keys.length);
            "#,
        &["first,later,inherited", "first,inherited", "0,1", "0"],
    );
}

#[test]
fn regression_property_copy_snapshots_survive_collecting_getters() {
    assert_output_in_execution_modes(
        r#"
            var symbol=Symbol('entry');
            function source() {return new Proxy({first:42, later:43, [symbol]:44}, {
                getOwnPropertyDescriptor(object,key) {$262.gc(); return Reflect.getOwnPropertyDescriptor(object,key);},
                get(object,key) {$262.gc(); return Reflect.get(object,key);}
            });}
            var target=Object.assign(1,source());
            print(target.valueOf()); print(target.first);print(target.later);print(target[symbol]);
            var spread={...source()};print(spread.first);print(spread.later);print(spread[symbol]);
            var {first,...rest}=source(); print(first);print(Object.hasOwn(rest,'first'));print(rest.later);print(rest[symbol]);
            var getterReads=0;
            var overwritten={get first() {getterReads++;return 99;},...{first:42}};
            print(overwritten.first);print(Object.getOwnPropertyDescriptor(overwritten,'first').writable);print(getterReads);
            var setterCalls=0;
            Object.assign({set first(value) {$262.gc();setterCalls++;print(value.rank);}}, {get first() {$262.gc();return {rank:45};}});
            print(setterCalls);
            Object.assign=function() {throw new Error('overridden assign');};
            print(({...{first:46}}).first);print(Object.keys({...null,...undefined}).length);
            "#,
        &[
            "1", "42", "43", "44", "42", "43", "44", "42", "false", "43", "44", "42", "true", "0",
            "45", "1", "46", "0",
        ],
    );
}

#[test]
fn regression_descriptor_snapshot_preserves_fresh_destination() {
    assert_output_in_execution_modes(
        r#"
            var symbol=Symbol('entry'), events=[];
            var source=new Proxy({first:42,later:43,[symbol]:44}, {
                getOwnPropertyDescriptor(object,key) {events.push(typeof key==='symbol' ? 'symbol' : key);$262.gc();return Reflect.getOwnPropertyDescriptor(object,key);}
            });
            var result=Object.getOwnPropertyDescriptors(source);
            print(result.first.value); print(result.later.value); print(result[symbol].value);print(events.join(','));
            print(Object.keys(result).join(','));
            var attributes=Object.getOwnPropertyDescriptor(result,'first');print(attributes.writable && attributes.enumerable && attributes.configurable);
            print(Object.getOwnPropertyDescriptors('ab')[0].value);
            "#,
        &[
            "42",
            "43",
            "44",
            "first,later,symbol",
            "first,later",
            "true",
            "a",
        ],
    );
}

#[test]
fn regression_object_create_preserves_collected_descriptor_records() {
    assert_output_in_execution_modes(
        r#"
            var reads = 0;
            var result = Object.create(null, {
                first: {get value() {reads++; return {rank:42};}},
                second: {get get() {reads++; $262.gc(); return function() {return 43;};}},
                third: {get value() {$262.gc(); return 44;}}
            });
            print(Object.getPrototypeOf(result) === null); print(result.first.rank);
            print(result.second); print(result.third); print(reads);
            var target = {};
            var marker = {rank:45};
            try {Object.defineProperties(target, {first:{value:42}, get second() {$262.gc(); throw marker;}});}
            catch (error) {print(error === marker);}
            print(Object.hasOwn(target,'first'));
            "#,
        &["true", "42", "43", "44", "2", "true", "false"],
    );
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

#[test]
fn regression_eval_property_sites_use_the_executing_program() {
    assert_output_in_execution_modes(
        r#"
            eval('var object = {a: 2, b: 3, c: 4}; object.a = object.b + object.c; print(object.a); print(object.b); print(object.c);');
            "#,
        &["7", "3", "4"],
    );
}
