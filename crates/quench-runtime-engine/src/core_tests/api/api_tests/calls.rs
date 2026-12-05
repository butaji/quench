//! Embedding API regressions: calls.

use super::*;

#[test]
fn regression_captured_values_and_calls_preserve_runtime_binding_state() {
    assert_output_in_execution_modes(
        r#"
            var captured = 1;
            function read() { return captured; }
            Object.defineProperty(globalThis, 'captured', {
                value: 2
            });
            print(read());
            var target = function () { return 4; };
            function invoke() { return target(); }
            globalThis.target = function () { return 5; };
            print(invoke());
            function lateRead() { return late; }
            try { lateRead(); } catch (error) { print(error.name); }
            const late = 8;
            print(lateRead());
            "#,
        &["2", "5", "ReferenceError", "8"],
    );
}

const FUNCTION_ARGUMENTS_RESIDUAL_SOURCE: &str = r#""function plain(a,b) {
  var first=plain.arguments, second=plain.arguments;
  print(first !== second); print(first.length === 4); print(first[0] === 7); print(first[1] === undefined); print(first[2] === 9); print(first[3] === 11);
  print(first.callee === plain); print(Object.prototype.toString.call(first) === '[object Arguments]'); print(Object.getPrototypeOf(first) === Object.prototype);
  print(Reflect.ownKeys(first).map(String).join(',') === '0,1,2,3,length,callee,Symbol(Symbol.iterator)');
  first[0]=17; delete first[2]; first.length=0;
  print(second[0] === 7); print(second[2] === 9); print(plain.arguments[0] === 7); print(a === 7);
  a=19; arguments[1]=23; arguments=null; $262.gc();
  print(plain.arguments[0] === 7); print(plain.arguments[1] === undefined); print(plain.arguments.length === 4);
}
print(plain.arguments === null); plain(7,undefined,9,11); print(plain.arguments === null);
function defaults(a=7) { var snapshot=defaults.arguments; print(snapshot.length === 2); print(snapshot[0] === undefined); print(snapshot[1] === 19); try {snapshot.callee;print(false);}catch(e){print(e instanceof TypeError);} }
defaults(undefined,19);
function rest(...values) { var snapshot=rest.arguments; print(snapshot[0] === 1); print(snapshot.length === 3); try {snapshot.callee;print(false);}catch(e){print(e instanceof TypeError);} }
rest(1,2,3);
function pattern({value}) { var snapshot=pattern.arguments; print(snapshot[0].value === 31); try {snapshot.callee;print(false);}catch(e){print(e instanceof TypeError);} }
pattern({value:31});
function recursive(n) { if(n) { recursive(n-1); print(recursive.arguments[0] === n); } else print(recursive.arguments[0] === 0); }
recursive(2);
function collecting(a) { a=null; arguments=null; $262.gc(); print(collecting.arguments[0].token === 37); }
collecting({token:37});
function constructor(a) { a=null; arguments=null; $262.gc(); print(constructor.arguments[0].token === 41); }
new constructor({token:41});
function arithmetic(a) { return a + 1; }
print(arithmetic({valueOf(){print(arithmetic.arguments[0] === this);return 43;}}) === 44);
var functions=[];
for(var index=0;index<2;index++) functions.push(function self(expected){print(self.arguments.callee === expected);});
for(var f of functions) f(f);
function shadow(arguments) { print(shadow.arguments[0] === 47); }
shadow(47);
"#;

#[test]
fn regression_function_arguments_retain_original_values_after_residual_round_trip() {
    let source = FUNCTION_ARGUMENTS_RESIDUAL_SOURCE;
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        let program = compile(source, "function-arguments.js").unwrap();
        let path =
            std::env::temp_dir().join(format!("quench-function-arguments-{}", std::process::id()));
        program.write_binary(&path).unwrap();
        let decoded = ResidualProgram::read_binary(&path).unwrap();
        std::fs::remove_file(path).unwrap();
        for program in [program, decoded] {
            let host = TestHost::default().with_test262();
            let output = host.clone();
            let mut runtime = Runtime::new(host);
            runtime.execute(&program).unwrap();
            assert_eq!(
                output.lines().as_slice(),
                &[
                    "true", "true", "true", "true", "true", "true", "true", "true", "true", "true",
                    "true", "true", "true", "true", "true", "true", "true", "true", "true", "true",
                    "true", "true", "true", "true", "true", "true", "true", "true", "true", "true",
                    "true", "true", "true", "true", "true", "true", "true", "true"
                ]
            );
        }
    }
}

#[test]
fn regression_caller_uses_execution_context_boundaries() {
    assert_output_in_execution_modes(
        r#"function inner() { return inner.caller; }
function outer() { return inner(); }
print(inner() === null); print(outer() === outer);
function throughCall() { return inner.call(null); }
function throughApply() { return inner.apply(null, []); }
function throughReflect() { return Reflect.apply(inner, null, []); }
var bound = inner.bind(null);
function throughBound() { return bound(); }
print(throughCall() === throughCall); print(throughApply() === throughApply);
print(throughReflect() === throughReflect); print(throughBound() === throughBound);
print([0].map(inner)[0] === null);
print(Array.from([0], inner)[0] === null);
function strictOuter() { 'use strict'; var answer=inner(); return answer; }
print(strictOuter() === null);
function direct() { return eval('inner()'); }
function nestedEval() { return eval('eval("inner()")'); }
print(direct() === direct); print(nestedEval() === nestedEval);
function recursive(n) { if(n) return recursive(n-1); return recursive.caller; }
print(recursive(2) === recursive);
var functions=[];
for(var i=0;i<2;i++) functions.push(function same() { return inner(); });
for(var f of functions) { $262.gc(); print(f() === f); }
print(inner.caller === null);
function getterOuter() { return {get value() { return inner(); }}.value; }
print(typeof getterOuter() === 'function');
function nestedNative() { return [0].map(function callback() { return inner(); })[0]; }
print(nestedNative().name === 'callback');
function throwsThenCalls() { try {[0].map(function(){throw 7;});}catch(e){} return inner(); }
print(throwsThenCalls() === throwsThenCalls);
"#,
        &[
            "true", "true", "true", "true", "true", "true", "true", "true", "true", "true", "true",
            "true", "true", "true", "true", "true", "true", "true",
        ],
    );
}

const ACTIVATION_CALLABLE_IDENTITY_SOURCE: &str = r#""
            var functions = [];
            for (var index = 0; index < 2; index++) {
              functions.push(function self() { return [self, arguments.callee]; });
            }
            for (var f of functions) { var result = f(); print(result[0] === f); print(result[1] === f); }
            $262.gc();
            for (var f of functions) { var result = f(); print(result[0] === f); print(result[1] === f); }
            var generators = [];
            for (var index = 0; index < 2; index++) { generators.push(function* self() { yield self; yield arguments.callee; }); }
            for (var f of generators) { var iterator = f(); $262.gc(); print(iterator.next().value === f); $262.gc(); print(iterator.next().value === f); }
            var asynchronous = [];
            for (var index = 0; index < 2; index++) { asynchronous.push(async function self() { print(self === asynchronous[index]); }); }
            for (var index = 0; index < 2; index++) { asynchronous[index](); }
            var firstPrototype = {label: 17}, secondPrototype = {label: 19};
            generators[0].prototype = firstPrototype; generators[1].prototype = secondPrototype;
            print(Object.getPrototypeOf(generators[0]()) === firstPrototype);
            print(Object.getPrototypeOf(generators[1]()) === secondPrototype);
            var simple = [], recursive = [];
            for (var index = 0; index < 2; index++) {
              simple.push(function self() { return self; });
              recursive.push(function self(n) { if (n) return self(n - 1); return [self, arguments.callee]; });
            }
            for (var f of simple) print(f() === f);
            for (var f of recursive) { var result = f(3); print(result[0] === f); print(result[1] === f); }
            var awaited = [], asyncGenerators = [];
            for (var index = 0; index < 2; index++) {
              awaited.push(async function self(expected) { await 0; $262.gc(); print(self === expected); print(arguments.callee === expected); });
              asyncGenerators.push(async function* self() { yield self; yield arguments.callee; });
            }
            for (var f of awaited) f(f);
            (async function() {
              for (var f of asyncGenerators) {
                var iterator = f(); $262.gc(); print((await iterator.next()).value === f);
                $262.gc(); print((await iterator.next()).value === f);
              }
            })();
            "#;

#[test]
fn regression_activation_retains_exact_callable_identity() {
    assert_output_in_execution_modes(
        ACTIVATION_CALLABLE_IDENTITY_SOURCE,
        &[
            "true", "true", "true", "true", "true", "true", "true", "true", "true", "true", "true",
            "true", "true", "true", "true", "true", "true", "true", "true", "true", "true", "true",
            "true", "true", "true", "true", "true", "true", "true", "true",
        ],
    );
}

#[test]
fn regression_captured_parameter_stores_preserve_argument_mapping() {
    assert_output_in_execution_modes(
        r#"
            function escaped(x) {
              var args = arguments;
              return {args: args, set() { eval(''); x = 7; return x; }};
            }
            var retained = escaped(4); $262.gc(); print(retained.set()); print(retained.args[0]);
            function disconnected(x) {
              delete arguments[0];
              function inner() { eval(''); x = 7; }
              inner(); print(x); print(arguments[0]);
            }
            disconnected(4);
            function unmapped(x) {
              'use strict';
              function inner() { eval(''); x = 7; }
              inner(); print(x); print(arguments[0]);
            }
            unmapped(4);
            "#,
        &["7", "7", "7", "undefined", "7", "4"],
    );
}

const PARAMETER_ARGUMENTS_SHADOWING_SOURCE: &str = r#""
            function replace(h = () => arguments) {
                var arguments = 0;
                print(h().length); print(arguments); print(arguments === h());
            }
            replace();
            function copy(h = () => arguments) {
                var arguments;
                print(h() === arguments);
                arguments = 42;
                print(h() === arguments); print(h().length);
            }
            copy();
            function parameter(arguments = 41, h = () => arguments) {
                print(arguments); print(h());
            }
            parameter();
            function write(a = (arguments = 43), h = () => arguments) {
                var arguments;
                print(a); print(arguments); arguments = 44; print(h());
            }
            write();
            function lexical(h = () => arguments) {
                try { print(arguments); } catch (error) {print(error instanceof ReferenceError);}
                let arguments = 44;
                print(arguments); print(h().length);
            }
            lexical();
            function nested(h = () => () => arguments) {
                var arguments = 0;
                print(h()().length);
            }
            nested();
            function mutate(h = () => {arguments = 45; return arguments;}) {
                var arguments;
                print(arguments.length); print(h()); print(arguments.length);
            }
            mutate();
            "#;

#[test]
fn regression_parameter_arguments_bindings_survive_body_shadowing() {
    assert_output_in_execution_modes(
        PARAMETER_ARGUMENTS_SHADOWING_SOURCE,
        &[
            "0", "0", "false", "true", "false", "0", "41", "41", "43", "43", "43", "true", "44",
            "0", "0", "0", "45", "0",
        ],
    );
}
