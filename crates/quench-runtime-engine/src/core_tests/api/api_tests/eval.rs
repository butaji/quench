//! Embedding API regressions: eval.

use super::*;

#[test]
fn regression_nested_eval_lookup_retains_outer_lexical_bindings() {
    assert_output_in_execution_modes(
        r#"
                var reads = [];
                for (let i = 0; i < 2; i++) {
                    const fixed = i + 7;
                    function middle() {
                        eval('0');
                        return () => {
                            eval('0');
                            print(i); print(fixed);
                            try { fixed = 10; } catch (error) { print(error.name); }
                            i += 2; print(i);
                        };
                    }
                    reads.push(middle());
                }
                $262.gc(); reads[0](); reads[1]();
            "#,
        &["0", "7", "TypeError", "2", "1", "8", "TypeError", "3"],
    );
}

#[test]
fn regression_iteration_eval_preserves_lexical_precedence() {
    assert_output_in_execution_modes(
        r#"
                function collision() {
                    var readers = [];
                    for (let i = 0; i < 2; i++) readers.push(() => eval('i'));
                    eval('var i = 9');
                    return readers;
                }
                var readers = collision();
                print(readers[0]()); print(readers[1]());
            "#,
        &["0", "1"],
    );
}

const EVAL_PRESERVES_STRICT_CONTEXT_FOR_NESTED_FUNCTION_EXPRESSIONS_PROGRAM: &str = r#"
            var sink = {};
            var outcomes = [];
            for (var binding of ['eval', 'arguments']) {
                var source = 'sink.fn = function ' + binding + '() {};';
                for (var mode = 0; mode < 3; mode++) {
                    try {
                        if (mode === 0) eval("'use strict'; " + source);
                        else if (mode === 1) {
                            (function () { 'use strict'; eval(source); })();
                        } else (0, eval)("'use strict'; " + source);
                        outcomes.push(false);
                    } catch (error) {
                        outcomes.push(error instanceof SyntaxError);
                    }
                    outcomes.push(Object.hasOwn(sink, 'fn'));
                }
            }
            print(outcomes.join(','));
            eval('sink.fn = function eval() {};');
            print(sink.fn.name);
            print(eval("'use strict'; (function () { return this; })()") === undefined);
            (function () {
                'use strict';
                print(eval('(function () { return this; })()') === undefined);
            })();
            print(eval("'use strict'; sink.eval = 1; sink.eval"));
            (function () {
                'use strict';
                print(eval('sink.arguments = 2; sink.arguments'));
            })();
            "#;

#[test]
fn regression_eval_preserves_strict_context_for_nested_function_expressions() {
    assert_output_in_execution_modes(
        EVAL_PRESERVES_STRICT_CONTEXT_FOR_NESTED_FUNCTION_EXPRESSIONS_PROGRAM,
        &[
            "true,false,true,false,true,false,true,false,true,false,true,false",
            "eval",
            "true",
            "true",
            "1",
            "2",
        ],
    );
}

#[test]
fn regression_eval_created_bindings_shadow_hoisted_captures() {
    assert_output_in_execution_modes(
        r#"
            var reference = 99;
            function owner() {
                function write() { 'use strict'; reference = 13; }
                function strictWrite() { 'use strict'; reference += 1; }
                function sloppyWrite() { with ({}) { reference = 15; } }
                eval('var reference = 1');
                write(); print(reference);
                strictWrite(); print(reference);
                sloppyWrite(); print(reference);
            }
            owner(); print(reference);
            "#,
        &["13", "14", "15", "99"],
    );
}

const EVAL_CREATED_BINDINGS_SHARE_CAPTURED_STORAGE_PROGRAM: &str = r#"
            var value = 42;
            function owner() {
                eval('var value = 5');
                var access = eval('(function(action) { if (action === "set") value = 9; return value; })');
                print(access()); print(value);
                value = 8;
                print(access()); print(value);
                access('set');
                print(access()); print(value);
                eval('var another = 1');
                print(access()); print(value);
                function shadow() {var value = 41; return eval('value');}
                print(shadow());
                print(access('delete'));
                return [access, () => value, () => eval('delete value')];
            }
            var escaped = owner();
            $262.gc();
            print(escaped[0]('set')); print(escaped[1]());
            print(escaped[2]()); print(escaped[1]());
            print(value);
            function* generator() {
                eval('var retained = 11');
                var read = () => retained;
                yield read;
                retained = 12;
                yield read;
            }
            var iterator = generator();
            var read = iterator.next().value;
            print(read()); iterator.next(); print(read());
            "#;

#[test]
fn regression_eval_created_bindings_share_captured_storage() {
    assert_output_in_execution_modes(
        EVAL_CREATED_BINDINGS_SHARE_CAPTURED_STORAGE_PROGRAM,
        &[
            "5", "5", "8", "8", "9", "9", "9", "9", "41", "9", "9", "9", "true", "42", "42", "11",
            "12",
        ],
    );
}

const EVAL_VAR_REUSES_EXISTING_ACTIVATION_BINDING_PROGRAM: &str = r#"
            var globalValue = 17;
            function existing(value) {
                var read = eval('var value = 4; (function() {return value;})');
                print(read()); print(value);
                value = 7;
                print(read()); print(value);
                eval('value = 9');
                print(read()); print(value);
                print(eval('delete value'));
                return read;
            }
            var escaped = existing(2);
            print(escaped()); print(globalValue);
            function initialized() {
                var value;
                eval('var value');
                value = 11;
                print(eval('value'));
            }
            initialized();
            function nested() {
                var value = 'outer';
                print(eval('var value = "inner"; eval("value")'));
                print(value);
            }
            nested();
            var arrow = (p = eval('var arguments = "param"'), q = () => arguments) => {
                var arguments = 'local';
                print(q()); print(arguments);
            };
            arrow();
            "#;

#[test]
fn regression_eval_var_reuses_existing_activation_binding() {
    assert_output_in_execution_modes(
        EVAL_VAR_REUSES_EXISTING_ACTIVATION_BINDING_PROGRAM,
        &[
            "4", "4", "7", "7", "9", "9", "false", "9", "17", "11", "inner", "inner", "param",
            "local",
        ],
    );
}

const ASSIGNMENT_RETAINS_REFERENCE_BEFORE_RHS_EVAL_PROGRAM: &str = r#"
            function simple(declaration) {
              var x = 0;
              var inner = (function() { x = (eval(declaration), 1); return x; })();
              print(inner); print(x);
            }
            simple('var x;'); simple('var x = 2;');
            function compound() {
              var x = 4;
              var inner = (function() { x += (eval('var x = 9;'), 3); return x; })();
              print(inner); print(x);
            }
            compound();
            function logical() {
              var x = 0;
              var inner = (function() { x ||= (eval('var x = 9;'), 3); return x; })();
              print(inner); print(x);
            }
            logical();
            var referenceGlobal = 4;
            function globalReference() { referenceGlobal = (eval('var referenceGlobal = 9;'), 7); print(referenceGlobal); }
            globalReference(); print(referenceGlobal);
            function ownLocal() { var x = 1; x = (eval('var x = 2;'), 3); print(x); }
            ownLocal();
            function lexical() { let x = 4; function inner() { x = (eval('var x = 9;'), $262.gc(), 7); print(x); } inner(); print(x); }
            lexical();
            function immutable() { const x = 4; function inner() { try { x = (eval('var x = 9;'), 7); } catch(e) { print(e instanceof TypeError); } print(x); } inner(); print(x); }
            immutable();
            function mapped(x) { function inner() { x = (eval('var x = 9;'), $262.gc(), 7); print(x); } inner(); print(x); print(arguments[0]); }
            mapped(4);
            function block() { let x = 4; { let x = 5; x = (eval(''), 7); print(x); } print(x); }
            block();
            "#;

#[test]
fn regression_assignment_retains_reference_before_rhs_eval() {
    assert_output_in_execution_modes(
        ASSIGNMENT_RETAINS_REFERENCE_BEFORE_RHS_EVAL_PROGRAM,
        // Pinned Test262 retains lref; local Node re-resolves after eval.
        &[
            "undefined",
            "1",
            "2",
            "1",
            "9",
            "7",
            "9",
            "3",
            "9",
            "7",
            "3",
            "9",
            "7",
            "true",
            "9",
            "4",
            "9",
            "7",
            "7",
            "7",
            "4",
        ],
    );
}

const DIRECT_EVAL_WRITES_CAPTURED_BINDINGS_PROGRAM: &str = r#"
            function strict(p) {
                'use strict';
                function inner() {eval('p = 17');}
                inner(); print(p); print(arguments[0]);
            }
            strict(); strict(1);
            function onlyEval(a) {eval('arguments[0] = 28'); return a;}
            print(onlyEval(1));
            function strictOnly(a) {'use strict'; return eval('arguments[0]');}
            print(strictOnly(29));
            function nestedArguments(a) {
                'use strict';
                function inner() {eval('arguments[0] = 30'); return eval('arguments.length');}
                print(inner()); print(arguments[0]);
            }
            nestedArguments(31);
            function escaped(p) {
                return function() {eval('p = 18'); return p;};
            }
            print(escaped(1)());
            function shadow(p) {
                return function() {var p = 2; eval('p = 19'); return p;};
            }
            print(shadow(1)());
            function declare(p) {
                function inner() {eval('var p = 20'); return p;}
                print(inner()); print(p);
            }
            declare(1);
            function lexical() {
                const fixed = 21;
                let mutable = 1;
                function inner() {
                    let local = 1;
                    eval('mutable = 22');
                    try {eval('fixed = 0');} catch (error) {print(error instanceof TypeError);}
                    try {eval('var local');} catch (error) {print(error instanceof SyntaxError);}
                    eval('var fixed = 26'); print(eval('fixed'));
                }
                inner(); print(mutable); print(fixed);
                function tdz() {eval('pending = 0');}
                try {tdz();} catch (error) {print(error instanceof ReferenceError);}
                let pending;
            }
            lexical();
            var named = function self() {
                function inner() {eval('self = 0'); return eval('self');}
                return inner();
            };
            print(named() === named);
            var strictNamed = function self() {
                'use strict';
                function inner() {eval('self = 0');}
                try {inner();} catch (error) {print(error instanceof TypeError);}
            };
            strictNamed();
            var globalValue = 23;
            function globalWrite() {eval('globalValue = 24'); print(eval('globalValue'));}
            globalWrite(); print(globalValue);
            var gets = 0, stored = 23;
            Object.defineProperty(globalThis, 'guestValue', {
                configurable: true, get() {gets++; return stored;}, set(value) {stored = value;}
            });
            function propertyWrite() {eval('guestValue = 25'); print(eval('guestValue'));}
            propertyWrite(); print(gets); print(stored);
            "#;

#[test]
fn regression_direct_eval_writes_captured_bindings() {
    assert_output_in_execution_modes(
        DIRECT_EVAL_WRITES_CAPTURED_BINDINGS_PROGRAM,
        &[
            "17",
            "undefined",
            "17",
            "1",
            "28",
            "29",
            "0",
            "31",
            "18",
            "19",
            "20",
            "1",
            "true",
            "true",
            "26",
            "22",
            "21",
            "true",
            "true",
            "true",
            "24",
            "24",
            "25",
            "1",
            "25",
        ],
    );
}

const COMPILED_EVAL_RETAINS_CALLER_METHOD_CONTEXT_PROGRAM: &str = r#"var events=[];
    class Base {
     method(v){events.push('method:'+this.tag);return this.count+v;}
     get value(){events.push('get:'+this.tag);return this.count;}
     set value(v){events.push('set:'+this.tag);this.count=v;}
    }
    class Derived extends Base {
     #hidden=11;
     constructor(){super();this.count=3;this.tag='D';}
     original(){return this.#hidden;}
     test(v){let local=2;
      print(eval('super.method(v+local)'));
      print(eval('super.value++; super.value'));
      print(eval('var retained=7; super.value + retained'));
      try{eval('retained');}catch(e){print(e instanceof ReferenceError);}
      print(eval('var n=this.#hidden; super.value+n'));
      print(eval('eval("super.value")'));
      print(eval('eval("this.#hidden")'));
      var Inner=eval('(class extends Derived {#hidden=22;read(){return this.#hidden;} })');
      var inner=new Inner();print(inner.read());print(inner.original());
      print(eval('(function f(){ /* exact */ return 1; })').toString());
      try{eval('return 1;');}catch(e){print(e instanceof SyntaxError);}
      return eval('(()=> /* retained */ super.value)');
     }
    }
    var instance=new Derived();var read=instance.test(4);print(read());print(read.toString());
    Object.setPrototypeOf(Derived.prototype,{get value(){return this.count+20;}});print(read());
    var home={get value(){return this.count;}};
    var object={count:2,__proto__:home,test(){
     print(eval('var leaked=5; super.value+leaked'));print(eval('leaked'));
     print(eval('with({x:3}){super.value+x}'));
     return eval('() => super.value');
    }};
    var objectRead=object.test();object.count=9;print(objectRead());
    try{(0,eval)('super.value');}catch(e){print(e instanceof SyntaxError);}
    "#;

#[test]
fn regression_compiled_eval_retains_caller_method_context() {
    assert_output_in_execution_modes(
        COMPILED_EVAL_RETAINS_CALLER_METHOD_CONTEXT_PROGRAM,
        &[
            "9",
            "4",
            "11",
            "true",
            "15",
            "4",
            "11",
            "22",
            "11",
            "function f(){ /* exact */ return 1; }",
            "true",
            "4",
            "()=> /* retained */ super.value",
            "24",
            "7",
            "5",
            "5",
            "9",
            "true",
        ],
    );
}

#[test]
fn regression_eval_defaults_capture_caller_and_infer_function_names() {
    assert_output_in_execution_modes(
        r#"
            function caller() {
                var offset = 39;
                function value() { return offset + 3; }
                eval('var f = function named([a = value(), ...rest]) { return a; };');
                print(f([]));
                print(f.name);
                eval('var inferred = function() {};');
                print(inferred.name);
            }
            caller();
            "#,
        &["42", "named", "inferred"],
    );
}

#[test]
fn regression_eval_name_reads_do_not_borrow_bytecode_cache_sites() {
    assert_output_in_execution_modes(
        r#"
            print(eval('(42)'));
            print(eval('({answer: 42})').answer);
            var expression = eval('(/a/)');
            print(expression.source);
            print(expression.test('a'));
            var visible = 7;
            print(eval('visible'));
            "#,
        &["42", "42", "a", "true", "7"],
    );
}

#[test]
fn regression_arguments_binding_survives_closure_and_direct_eval() {
    assert_output_in_execution_modes(
        r#"
            function countArguments(a, b, c, d) {
                return (() => arguments.length)();
            }
            function evalArgumentsLength() {
                eval("arguments.length = 42");
                return arguments.length;
            }
            print(countArguments());
            print(countArguments(1, 2, 3));
            print(countArguments(1, 2, 3, 4));
            print(evalArgumentsLength());
            "#,
        &["0", "3", "4", "42"],
    );
}
