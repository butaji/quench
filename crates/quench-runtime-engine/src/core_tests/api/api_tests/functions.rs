//! Embedding API regressions: functions.

use super::*;

#[test]
fn regression_dynamic_functions_survive_collecting_prototype_getters() {
    assert_output_in_execution_modes(
        r#"
            var constructors = [Function, (async function() {}).constructor, (function*() {}).constructor, (async function*() {}).constructor];
            for (var Constructor of constructors) {
                var prototype = {rank: 42};
                var reads = 0;
                var target = new Proxy(function Target() {}, {get(object, key, receiver) {
                    if (key === 'prototype') {reads++; $262.gc(); return prototype;}
                    return Reflect.get(object, key, receiver);
                }});
                var result = Reflect.construct(Constructor, ['return 42'], target);
                print(typeof result);
                print(Object.getPrototypeOf(result) === prototype);
                print(Function.prototype.toString.call(result).includes('return 42'));
                print(reads);
            }
            "#,
        &[
            "function", "true", "true", "1", "function", "true", "true", "1", "function", "true",
            "true", "1", "function", "true", "true", "1",
        ],
    );
}

#[test]
fn regression_dynamic_function_fallback_uses_foreign_intrinsics() {
    assert_output_in_execution_modes(
        r#"
            var foreign = $262.createRealm();
            foreign.evalScript('globalThis.kinds = [Function, (async function() {}).constructor, (function*() {}).constructor, (async function*() {}).constructor]; globalThis.Target = function Target() {};');
            var constructors = [Function, (async function() {}).constructor, (function*() {}).constructor, (async function*() {}).constructor];
            var prototypes = foreign.global.kinds.map(function(Constructor) {return Constructor.prototype;});
            var reads = 0;
            for (var name of ['Function', 'AsyncFunction', 'GeneratorFunction', 'AsyncGeneratorFunction']) {
                Object.defineProperty(foreign.global, name, {configurable: true, get() {reads++; $262.gc(); return {prototype: {}};}});
            }
            for (var index = 0; index < constructors.length; index++) {
                var targetReads = 0;
                var target = new Proxy(foreign.global.Target, {get(object, key, receiver) {
                    if (key === 'prototype') {targetReads++; $262.gc(); return null;}
                    return Reflect.get(object, key, receiver);
                }});
                var result = Reflect.construct(constructors[index], ['return 42'], target);
                print(Object.getPrototypeOf(result) === prototypes[index]);
                print(targetReads);
            }
            print(reads);
            for (var Constructor of constructors) {
                var marker = {};
                var target = new Proxy(function Target() {}, {get(object, key, receiver) {
                    if (key === 'prototype') {$262.gc(); throw marker;}
                    return Reflect.get(object, key, receiver);
                }});
                try {Reflect.construct(Constructor, ['return 42'], target); print(false);}
                catch (error) {print(error === marker);}
            }
            "#,
        &[
            "true", "1", "true", "1", "true", "1", "true", "1", "0", "true", "true", "true", "true",
        ],
    );
}

const NATIVE_FUNCTION_SOURCE_USES_INSTALLED_NAMES_WITHOUT_GUEST_READS_SCRIPT: &str = r#"
            var functions = [Array, Object.prototype.toString, decodeURI, Math.asin,
                String.prototype.blink, RegExp.prototype[Symbol.split],
                Object.getOwnPropertyDescriptor(RegExp.prototype, 'flags').get,
                Object.getOwnPropertyDescriptor(Object.prototype, '__proto__').get,
                Object.getOwnPropertyDescriptor(Object.prototype, '__proto__').set];
            var stringify = Function.prototype.toString;
            for (var fn of functions) print(stringify.call(fn));
            var original = stringify.call(Array);
            var bound = Array.bind();
            Object.defineProperty(Array, 'name', {get() {
                $262.gc(); throw new Error('name must not be read');
            }});
            $262.gc();
            print(stringify.call(Array) === original);
            print(stringify.call(new Proxy(Array, {get() {
                throw new Error('proxy trap must not run');
            }})));
            print(stringify.call(bound));
            print(stringify.call(function actual() { return 42; }));
            print(stringify.call(async function /* async */ () { return 42; }));
            print(stringify.call(function* /* generator */ () { yield 42; }));
            Object.freeze(Array);
            print(Object.isFrozen(Array));
            print(Object.isFrozen(new Proxy(Array, {})));
            var thrower = (function() {
                'use strict';
                return Object.getOwnPropertyDescriptor(arguments, 'callee').get;
            })();
            print(Object.isFrozen(thrower));
            print(Reflect.ownKeys(thrower).sort().join(','));
            "#;

#[test]
fn regression_native_function_source_uses_installed_names_without_guest_reads() {
    assert_output_in_execution_modes(
        NATIVE_FUNCTION_SOURCE_USES_INSTALLED_NAMES_WITHOUT_GUEST_READS_SCRIPT,
        &[
            "function Array() { [native code] }",
            "function toString() { [native code] }",
            "function decodeURI() { [native code] }",
            "function asin() { [native code] }",
            "function blink() { [native code] }",
            "function [Symbol.split]() { [native code] }",
            "function get flags() { [native code] }",
            "function get __proto__() { [native code] }",
            "function set __proto__() { [native code] }",
            "true",
            "function () { [native code] }",
            "function () { [native code] }",
            "function actual() { return 42; }",
            "async function /* async */ () { return 42; }",
            "function* /* generator */ () { yield 42; }",
            "true",
            "true",
            "true",
            "length,name",
        ],
    );
}

const DYNAMIC_FUNCTION_DISPLAY_NAME_IS_NOT_A_LEXICAL_BINDING_SCRIPT: &str = r#"
            var created = Function('return typeof anonymous');
            print(created.name);
            print(created.length);
            print(created());
            print(created.toString().startsWith('function anonymous('));
            print(Function('return function() {return typeof anonymous;}')()());
            print(Function("return function() {eval(''); return typeof anonymous;}")()());
            print(Function("return eval('(typeof anonymous)')")());
            print(Function("'use strict'; return typeof anonymous")());
            try {Function('return anonymous')(); print(false);}
            catch (error) {print(error instanceof ReferenceError);}
            globalThis.anonymous = 42;
            print(Function('return anonymous')());
            print(Function('return function() {return anonymous;}')()());
            delete globalThis.anonymous;
            print(Function('anonymous', 'return anonymous')(43));
            print(Function('var anonymous = 44; return anonymous')());
            print((function anonymous() {return typeof anonymous;})());
            var Generator = (function*() {}).constructor;
            var Async = (async function() {}).constructor;
            var AsyncGenerator = (async function*() {}).constructor;
            for (var Constructor of [Generator, Async, AsyncGenerator]) {
                print(Constructor('return typeof anonymous').name);
            }
            print(Generator('return typeof anonymous')().next().value);
            Async('return typeof anonymous')().then(print);
            AsyncGenerator('return typeof anonymous')().next().then(function(step) {
                print(step.value);
            });
            "#;

#[test]
fn regression_dynamic_function_display_name_is_not_a_lexical_binding() {
    assert_output_in_execution_modes(
        DYNAMIC_FUNCTION_DISPLAY_NAME_IS_NOT_A_LEXICAL_BINDING_SCRIPT,
        &[
            "anonymous",
            "0",
            "undefined",
            "true",
            "undefined",
            "undefined",
            "undefined",
            "undefined",
            "true",
            "42",
            "42",
            "43",
            "44",
            "function",
            "anonymous",
            "anonymous",
            "anonymous",
            "undefined",
            "undefined",
            "undefined",
        ],
    );
}

const BOUND_FUNCTION_SURVIVES_COLLECTING_METADATA_GETTERS_SCRIPT: &str = r#"
            function target(first, second) { return this.base + first.value + second; }
            Object.defineProperty(target, 'length', {
                configurable: true,
                get() { print('length'); $262.gc(); return 2; }
            });
            Object.defineProperty(target, 'name', {
                configurable: true,
                get() { print('name'); $262.gc(); return 'target'; }
            });
            var bound = target.bind({base: 40}, {value: 1});
            $262.gc();
            print(bound.name);
            print(bound.length);
            print(bound(1));
            var name = Object.getOwnPropertyDescriptor(bound, 'name');
            var length = Object.getOwnPropertyDescriptor(bound, 'length');
            print(name.writable + ',' + name.enumerable + ',' + name.configurable);
            print(length.writable + ',' + length.enumerable + ',' + length.configurable);
            for (var property of ['length', 'name']) {
                var marker = {};
                var victim = function() {};
                Object.defineProperty(victim, property, {
                    get() { $262.gc(); throw marker; }
                });
                try { victim.bind(null); }
                catch (error) { print(error === marker); }
            }
            "#;

#[test]
fn regression_bound_function_survives_collecting_metadata_getters() {
    assert_output_in_execution_modes(
        BOUND_FUNCTION_SURVIVES_COLLECTING_METADATA_GETTERS_SCRIPT,
        &[
            "length",
            "name",
            "bound target",
            "1",
            "42",
            "false,false,true",
            "false,false,true",
            "true",
            "true",
        ],
    );
}

const CALL_TARGET_AST_PRESERVES_SOURCE_AND_ABRUPT_REFERENCE_ORDER_SCRIPT: &str = r#"var index=0;var method={["m"+ ++index](){return 1;}};print(method.m1());print(index);
var effects=[];function target(){effects.push('call');return {valueOf(){effects.push('numeric');return 1;}};}
function rhs(){effects.push('rhs');return 1;}
function rejected(code){effects=[];try{eval(code);print('accepted');}catch(e){print(e instanceof ReferenceError);}print(effects.join(','));}
for(var code of ['target() = rhs()','target() += rhs()','++target()','--target()','target()++','target()--','(target()) = rhs()','target(target() = rhs()) = rhs()','`${target() = rhs()}`','for(target() in {a:1}){}','[method.result = (target() = rhs())] = [undefined]','({[target() = rhs()]: method.result} = {})']){rejected(code);}
var iterable={[Symbol.iterator](){effects.push('iterator');return {next(){$262.gc();effects.push('next');return {value:1,done:false};},return(){effects.push('close');return {done:true};}};}};
rejected('for(target() of iterable){}');
var getter={get fn(){effects.push('get');return function(){effects.push('call');return 1;};}};
rejected('++getter.fn()');
for(var code of ['target() ||= rhs()','target?.() = rhs()','[target()] = [1]','[target() = 1] = [undefined]','[...target()] = []','({a:target()} = {a:1})','({...target()} = {})']){
 try{Function(code);print('accepted');}catch(e){print(e instanceof SyntaxError);}
}
function original(){target()=rhs();}print(original.toString());
var key='\0oxc:call-assignment-target';var ordinary={};ordinary[key]=17;print(ordinary[key]);
try{new (class C{field=eval('target(arguments)=rhs()');})();}catch(e){print(e instanceof SyntaxError);}
"#;

const CALL_TARGET_AST_PRESERVES_SOURCE_AND_ABRUPT_REFERENCE_ORDER_SCRIPT_OUTPUT: &[&str] = &[
    "1",
    "1",
    "true",
    "call",
    "true",
    "call",
    "true",
    "call",
    "true",
    "call",
    "true",
    "call",
    "true",
    "call",
    "true",
    "call",
    "true",
    "call",
    "true",
    "call",
    "true",
    "call",
    "true",
    "call",
    "true",
    "call",
    "true",
    "iterator,next,call,close",
    "true",
    "get,call",
    "true",
    "true",
    "true",
    "true",
    "true",
    "true",
    "true",
    "function original(){target()=rhs();}",
    "17",
    "true",
];

#[test]
fn regression_call_target_ast_preserves_source_and_abrupt_reference_order() {
    assert_output_in_execution_modes(
        CALL_TARGET_AST_PRESERVES_SOURCE_AND_ABRUPT_REFERENCE_ORDER_SCRIPT,
        CALL_TARGET_AST_PRESERVES_SOURCE_AND_ABRUPT_REFERENCE_ORDER_SCRIPT_OUTPUT,
    );
}
