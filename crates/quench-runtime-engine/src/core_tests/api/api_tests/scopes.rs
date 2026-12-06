//! Embedding API regressions: scopes.

use super::*;

const DYNAMIC_NAME_LOOKUP_FALLBACKS_SOURCE: &str = r#"
                function factory() {
                    var reads = [];
                    for (let i = 0; i < 2; i++) {
                        reads.push(function reader() {
                            eval('0');
                            print(typeof i); print(i); i += 3; print(i);
                            print(delete i); print(reader === eval('reader'));
                            eval('var i = 9'); print(i); i = 10; print(i);
                            print(delete i); print(i);
                        });
                    }
                    return reads;
                }
                var reads = factory(); $262.gc(); reads[0](); reads[1]();
                function immutableFactory() {
                    const fixed = 7;
                    return function () {
                        eval('0'); print(fixed);
                        try { fixed = 8; } catch (error) { print(error.name); }
                        eval('var fixed = 9'); fixed = 10; print(fixed);
                        print(delete fixed); print(fixed);
                    };
                }
                immutableFactory()();
                var self = function self() {
                    eval('0'); print(typeof self);
                    eval('var self = 4'); print(self); self = 5; print(self);
                    print(delete self); print(typeof self);
                };
                self();
                function parameterFactory(value) {
                    return function () {
                        eval('var value = true');
                        print(typeof value); print(value); print(delete value);
                        print(typeof value); print(value);
                    };
                }
                parameterFactory(1)();
            "#;

const DYNAMIC_NAME_LOOKUP_FALLBACKS_OUTPUT: &[&str] = &[
    "number",
    "0",
    "3",
    "false",
    "true",
    "9",
    "10",
    "true",
    "3",
    "number",
    "1",
    "4",
    "false",
    "true",
    "9",
    "10",
    "true",
    "4",
    "7",
    "TypeError",
    "10",
    "true",
    "7",
    "function",
    "4",
    "5",
    "true",
    "function",
    "boolean",
    "true",
    "true",
    "number",
    "1",
];

#[test]
fn regression_dynamic_name_lookup_retains_lexical_fallbacks() {
    assert_output_in_execution_modes(
        DYNAMIC_NAME_LOOKUP_FALLBACKS_SOURCE,
        DYNAMIC_NAME_LOOKUP_FALLBACKS_OUTPUT,
    );
}

#[test]
fn regression_scope_clones_preserve_catch_bindings_and_residual_plans() {
    let source = r#"
            function captures() {
                var reads = [];
                for (let i = 0; i < 2; i++) {
                    try { throw i; } catch (error) { reads.push(() => [i, error]); }
                }
                return reads;
            }
            var reads = captures();
            $262.gc();
            print(reads[0]().join(',')); print(reads[1]().join(','));
            var call = 0, same;
            for (const binding = {}; call < 2; call++) {
                if (call === 0) same = () => binding;
                else print(same() === binding);
            }
        "#;
    assert_output_in_execution_modes(source, &["0,0", "1,1", "true"]);
    let program = Engine::specialize(source, "scope-clone-binary.js").unwrap();
    assert!(
        program
            .functions
            .iter()
            .any(|function| !function.environment_clones.is_empty())
    );
    let path = std::env::temp_dir().join(format!("quench-scope-clone-{}", std::process::id()));
    program.write_binary(&path).unwrap();
    let decoded = ResidualProgram::read_binary(&path).unwrap();
    std::fs::remove_file(path).unwrap();
    let host = TestHost::default().with_test262();
    let view = host.clone();
    Runtime::new(host).execute(&decoded).unwrap();
    assert_eq!(view.lines().as_slice(), ["0,0", "1,1", "true"]);
}

const ITERATION_SLOTS_BINDING_IDENTITY_SOURCE: &str = r#"
                function counter(value) {
                    var readers = [];
                    for (let i = 0; i < 2; i++) {
                        readers.push(() => [i, value, arguments[0]]);
                        value++;
                    }
                    return readers;
                }
                var readers = counter(0);
                $262.gc();
                print(readers[0]().join(',')); print(readers[1]().join(','));
                function nested() {
                    var readers = [], increment;
                    for (let outer = 0; outer < 1; outer++) {
                        increment = () => ++outer;
                        for (let inner = 0; inner < 2; inner++) {
                            readers.push(() => [outer, inner]);
                        }
                        increment();
                        print(readers[0]().join(',')); print(readers[1]().join(','));
                    }
                    return readers;
                }
                readers = nested();
                $262.gc();
                print(readers[0]().join(',')); print(readers[1]().join(','));
                function blocks() {
                    var readers = [], i = 0, increment;
                    let enclosing = 0;
                    while (i < 2) {
                        let local = i++;
                        readers.push(() => [local, enclosing]);
                        enclosing++;
                        increment = () => ++local;
                    }
                    print(increment());
                    return readers;
                }
                readers = blocks();
                $262.gc();
                print(readers[0]().join(',')); print(readers[1]().join(','));
            "#;

const ITERATION_SLOTS_BINDING_IDENTITY_OUTPUT: &[&str] = &[
    "0,2,2", "1,2,2", "1,0", "1,1", "1,0", "1,1", "2", "0,2", "2,2",
];

#[test]
fn regression_iteration_slots_preserve_enclosing_binding_identity() {
    assert_output_in_execution_modes(
        ITERATION_SLOTS_BINDING_IDENTITY_SOURCE,
        ITERATION_SLOTS_BINDING_IDENTITY_OUTPUT,
    );
}

const ITERATION_VIEWS_DYNAMIC_BINDINGS_SOURCE: &str = r#"
                var readers = [], initialize, instance = {}, calls = 0;
                class Base {
                    constructor() { calls++; $262.gc(); return instance; }
                }
                class Derived extends Base {
                    constructor() {
                        for (let i = 0; i < 2; i++) {
                            readers.push(() => [i, this, new.target]);
                        }
                        initialize = () => super();
                    }
                }
                try { new Derived(); } catch (error) { print(error.name); }
                for (var read of readers) {
                    try { read(); } catch (error) { print(error.name); }
                }
                print(initialize() === instance);
                $262.gc();
                for (var read of readers) {
                    var result = read();
                    print(result[0]); print(result[1] === instance); print(result[2] === Derived);
                }
                try { initialize(); } catch (error) { print(error.name); }
                print(calls);
                var erase;
                function factory() {
                    var readers = [];
                    eval('var dynamic = 0');
                    for (let i = 0; i < 2; i++) {
                        readers.push(() => [i, dynamic]);
                        eval('dynamic += 1');
                    }
                    erase = () => eval('delete dynamic');
                    return readers;
                }
                var dynamicReaders = factory();
                $262.gc();
                print(dynamicReaders[0]().join(',')); print(dynamicReaders[1]().join(','));
                print(erase());
                for (var read of dynamicReaders) {
                    try { read(); } catch (error) { print(error.name); }
                }
                "#;

const ITERATION_VIEWS_DYNAMIC_BINDINGS_OUTPUT: &[&str] = &[
    "ReferenceError",
    "ReferenceError",
    "ReferenceError",
    "true",
    "0",
    "true",
    "true",
    "1",
    "true",
    "true",
    "ReferenceError",
    "2",
    "0,2",
    "1,2",
    "true",
    "ReferenceError",
    "ReferenceError",
];

#[test]
fn regression_iteration_views_share_function_dynamic_bindings() {
    assert_output_in_execution_modes(
        ITERATION_VIEWS_DYNAMIC_BINDINGS_SOURCE,
        ITERATION_VIEWS_DYNAMIC_BINDINGS_OUTPUT,
    );
}

#[test]
fn regression_suspended_with_scopes_survive_gc_and_closure_capture() {
    assert_output_in_execution_modes(
        r#"
var x="outer",saved;function* f(){with({x:"inner"}){saved=()=>x;try{yield x;yield eval("x");}finally{$262.gc();print(saved());print(x);}}}var g=f();print(g.next().value);$262.gc();print(g.next().value);$262.gc();print(g.return("done").value);print(saved());print(x);
var x="outer";async function asyncRun(){with({x:"inner"}){await 0;$262.gc();print(x);await 0;print(eval("x"));}}asyncRun();$262.gc();print(x);
            "#,
        &[
            "inner", "inner", "inner", "inner", "done", "inner", "outer", "outer", "inner", "inner",
        ],
    );
}

#[test]
fn regression_with_binding_key_survives_collecting_unscopables() {
    assert_output_in_execution_modes(
        r#"
            var keys = [];
            var object = new Proxy({x: 3}, {
                has(target, key) { keys.push(String(key)); return Reflect.has(target, key); },
                get(target, key, receiver) {
                    if (key === Symbol.unscopables) { $262.gc(); return {}; }
                    return Reflect.get(target, key, receiver);
                }
            });
            var result;
            with (object) { result = x; }
            print(result);
            print(keys.join(','));
            "#,
        &["3", "result,x,x"],
    );
}

const LET_LABEL_SOURCE: &str = r#"for(var label of ['let','l\\u0065t','l\\u{65}t']){
  var block=label+':{marker=43;break '+label+';marker=99;}';
  print(Function('var marker=0;'+block+'return marker;')()===43);
  print((function(){var marker=0;eval(block);return marker;})()===43);
  print((0,eval)('var marker=0;'+block+'marker;')===43);delete globalThis.marker;
  var loop=label+':for(var i=0;i<3;i++){marker++;continue '+label+';marker=99;}';
  print(Function('var marker=0;'+loop+'return marker;')()===3);
  for(var prefix of ['"use strict";','"use strict"\n']){
    var source=prefix+label+':42;';
    try{Function(source);print(false);}catch(e){print(e instanceof SyntaxError);}
    try{eval(source);print(false);}catch(e){print(e instanceof SyntaxError);}
    try{(0,eval)(source);print(false);}catch(e){print(e instanceof SyntaxError);}
  }
  print(Function('if(true) '+label+': {return 47;}')()===47);
  try{Function(label+':'+label+':;');print(false);}catch(e){print(e instanceof SyntaxError);}
}
print(Function('let /* comment */ : {return 53;}')()===53);
print(Function('let\n: {return 59;}')()===59);
print(Function('let x=61; return x;')()===61);
print(Function('var let=2; let+=3; return let;')()===5);
print(Function('let x=2; {let x=3;} return x;')()===2);
print((function(){'use strict';try{eval('let:42');return false;}catch(e){return e instanceof SyntaxError;}})());
try{Function('let: let x=3;');print(false);}catch(e){print(e instanceof SyntaxError);}
print(Function('var let=2; let.foo=3; let( );') instanceof Function);
"#;

#[test]
fn regression_let_labels_share_identifier_syntax_and_strictness() {
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        let program = compile(LET_LABEL_SOURCE, "let-label.js").unwrap();
        let path = std::env::temp_dir().join(format!("quench-let-label-{}", std::process::id()));
        program.write_binary(&path).unwrap();
        let decoded = ResidualProgram::read_binary(&path).unwrap();
        std::fs::remove_file(path).unwrap();
        for program in [program, decoded] {
            let host = TestHost::default().with_test262();
            let output = host.clone();
            let mut runtime = Runtime::new(host);
            runtime.execute(&program).unwrap();
            assert_eq!(output.lines().as_slice(), &["true"; 44]);
        }
    }
}

#[test]
fn regression_global_object_bindings_use_inherited_presence_and_receiver() {
    let source = r#"var old=Object.getPrototypeOf(globalThis), target=Object.create(old), events=[], receivers=[], gets=0, sets=0, reason={}, throwing=false;
Object.defineProperty(target,'qq_plain',{configurable:true,value:undefined});Object.setPrototypeOf(globalThis,target);
print(qq_plain===undefined);print(typeof qq_plain==='undefined');
var proxy=new Proxy(target,{has(t,k){if(k==='qq_virtual'){events.push('has');$262.gc();return true;}if(k==='qq_absent'){events.push('absent-has');return false;}if(k==='qq_throw' && throwing)throw reason;return Reflect.has(t,k);},get(t,k,r){if(k==='qq_virtual'){events.push('get');receivers.push(r);$262.gc();return undefined;}if(k==='qq_absent'){gets++;return 41;}if(k==='qq_throw')throw reason;return Reflect.get(t,k,r);},set(t,k,v,r){if(k==='qq_virtual'){sets++;receivers.push(r);$262.gc();}return Reflect.set(t,k,v,r);}});
Object.setPrototypeOf(globalThis,proxy);
print(qq_virtual===undefined);print(events.join('|')==='has|get');print(receivers[0]===globalThis);events=[];
print(typeof qq_virtual==='undefined');print(events.join('|')==='has|get');events=[];
for(var i=0;i<2;i++){print(qq_virtual===undefined);}print(events.join('|')==='has|get|has|get');events=[];
try{qq_absent;print(false);}catch(e){print(e instanceof ReferenceError);}print(gets===0);print(typeof qq_absent==='undefined');print(gets===0);
throwing=true;try{qq_throw;print(false);}catch(e){print(e===reason);}try{typeof qq_throw;print(false);}catch(e){print(e===reason);}throwing=false;
Object.defineProperty(target,'qq_throw',{value:17,configurable:true});try{qq_throw;print(false);}catch(e){print(e===reason);}delete target.qq_throw;
(function(){'use strict';qq_virtual=23;})();print(sets===1);print(globalThis.qq_virtual===23);print(receivers[receivers.length-1]===globalThis);delete globalThis.qq_virtual;
(function(){'use strict';qq_virtual={value:43};})();print(sets===2 && globalThis.qq_virtual.value===43);delete globalThis.qq_virtual;
Object.defineProperty(globalThis,'qq_own',{value:undefined,configurable:true});print(qq_own===undefined);print(typeof qq_own==='undefined');delete globalThis.qq_own;
var receiver;target.qq_callable=function(){receiver=this;return 29;};print(qq_callable()===29 && receiver===globalThis);target.qq_callable=function(){'use strict';return this;};print(qq_callable()===undefined);
var count=0, shadowProxy=new Proxy(target,{has(t,k){if(k==='qq_shadow')count++;return Reflect.has(t,k);},get(t,k,r){if(k==='qq_shadow')count++;return Reflect.get(t,k,r);}});Object.setPrototypeOf(globalThis,shadowProxy);
(function(){let qq_shadow=31;print(qq_shadow===31);print(typeof qq_shadow==='number');qq_shadow=37;print(qq_shadow===37);})();print(count===0);
Object.setPrototypeOf(globalThis,target);print(eval('qq_plain')===undefined);print((0,eval)('qq_plain')===undefined);print(Function('return qq_plain')()===undefined);
Object.setPrototypeOf(globalThis,old);try{qq_plain;print(false);}catch(e){print(e instanceof ReferenceError);}print(typeof qq_plain==='undefined');
"#;
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        let program = compile(source, "global-proxy.js").unwrap();
        let path = std::env::temp_dir().join(format!("quench-global-proxy-{}", std::process::id()));
        program.write_binary(&path).unwrap();
        let decoded = ResidualProgram::read_binary(&path).unwrap();
        std::fs::remove_file(path).unwrap();
        for program in [program, decoded] {
            let host = TestHost::default().with_test262();
            let output = host.clone();
            let mut runtime = Runtime::new(host);
            runtime.execute(&program).unwrap();
            assert_eq!(output.lines().as_slice(), &["true"; 34]);
        }
    }
}

#[test]
fn regression_with_unscopables_retains_block_lexical_fallbacks() {
    assert_output_in_execution_modes(
        r#"
                var object = {value: 90, [Symbol.unscopables]: {value: true}};
                {let value = 11; with (object) {
                    print(value); value = 12; print(value); print(typeof value); print(delete value);
                } print(value);}
                {let value = 21; with (object) {print(value);}}
                {let value = 31; with (object) {
                    {let value = 32; print(value);}
                    print(value);
                }}
                {const value = 41; with (object) {
                    print(value); try {value = 42;} catch (error) {print(error instanceof TypeError);}
                }}
                object[Symbol.unscopables].value = false;
                {const value = 51; with (object) {value = 52; print(value); print(delete value);} print(value);}
                {with (object) {try {print(later);} catch (error) {print(error instanceof ReferenceError);}}
                    let later = 61;}
                object.value = 71; object[Symbol.unscopables].value = true;
                {let value = 72; with (object) {print(eval('value')); eval('value = 73'); print(value);} print(value);}
                {let value = 81; with (object) {
                    function read() {return value;} print(read()); $262.gc(); print(read());
                }}
                {let fill = 33; with (Array.prototype) {print(fill);}}
                var collecting = {callable() {return 0;},
                    get [Symbol.unscopables]() {$262.gc(); return {callable: true};}};
                {let callable = function () {'use strict'; print(this === undefined); return {rank: 91};};
                    with (collecting) {print(callable().rank);}}
            "#,
        &[
            "11", "12", "number", "false", "12", "21", "32", "31", "41", "true", "52", "true",
            "51", "true", "72", "73", "73", "81", "81", "33", "true", "91",
        ],
    );
}
