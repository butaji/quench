//! Embedding API regressions: errors.

use super::*;

const ERROR_RESULTS_SURVIVE_COLLECTING_MESSAGE_AND_CAUSE_PROGRAM: &str = r#"
            for (var Constructor of [Error, EvalError, RangeError, ReferenceError, SyntaxError, TypeError, URIError]) {
                for (var mode of ['call', 'construct']) {
                    var marker = {rank: 7};
                    var message = {toString() {$262.gc(); return 'message';}};
                    var options = {get cause() {$262.gc(); return marker;}};
                    var error = mode === 'call' ? Constructor(message, options) : new Constructor(message, options);
                    print(error.message);
                    print(error.cause === marker);
                    print(Object.getOwnPropertyDescriptor(error, 'message').enumerable);
                }
            }
            var marker = {rank: 8};
            var suppressed = {rank: 9};
            var error = new SuppressedError(marker, suppressed, {toString() {$262.gc(); return 'suppressed';}});
            print(error.message);
            print(error.error === marker);
            print(error.suppressed === suppressed);
            "#;

const ERROR_RESULTS_SURVIVE_COLLECTING_MESSAGE_AND_CAUSE_OUTPUT: &[&str] = &[
    "message",
    "true",
    "false",
    "message",
    "true",
    "false",
    "message",
    "true",
    "false",
    "message",
    "true",
    "false",
    "message",
    "true",
    "false",
    "message",
    "true",
    "false",
    "message",
    "true",
    "false",
    "message",
    "true",
    "false",
    "message",
    "true",
    "false",
    "message",
    "true",
    "false",
    "message",
    "true",
    "false",
    "message",
    "true",
    "false",
    "message",
    "true",
    "false",
    "message",
    "true",
    "false",
    "suppressed",
    "true",
    "true",
];

#[test]
fn regression_error_results_survive_collecting_message_and_cause() {
    assert_output_in_execution_modes(
        ERROR_RESULTS_SURVIVE_COLLECTING_MESSAGE_AND_CAUSE_PROGRAM,
        ERROR_RESULTS_SURVIVE_COLLECTING_MESSAGE_AND_CAUSE_OUTPUT,
    );
}

const ERROR_CONSTRUCTORS_RESOLVE_PROTOTYPE_BEFORE_MESSAGE_AND_CAUSE_PROGRAM: &str = r#"var constructors=[Error,EvalError,RangeError,ReferenceError,SyntaxError,TypeError,URIError,SuppressedError,AggregateError];
function argumentsFor(C, message, options, errors){return C===AggregateError?[errors,message,options]:C===SuppressedError?[17,19,message,options]:[message,options];}
for(var C of constructors){
 var log=[], marker={}, options=new Proxy({cause:marker},{has(t,k){log.push('has:'+k);return Reflect.has(t,k);},get(t,k,r){log.push('cause');$262.gc();return Reflect.get(t,k,r);}});
 var message={toString(){log.push('message');$262.gc();return 'value';}};
 var errors={[Symbol.iterator](){log.push('iterator');var i=0;return {next(){log.push('next');return {done:i++>0,value:23};}};}};
 var target=new Proxy(C,{get(t,k,r){if(k==='prototype'){log.push('prototype');$262.gc();}return Reflect.get(t,k,r);}});
 var value=new target(...argumentsFor(C,message,options,errors));
 var expected=C===SuppressedError?'prototype|message':C===AggregateError?'prototype|message|has:cause|cause|iterator|next|next':'prototype|message|has:cause|cause';
 print(log.join('|')===expected);print(Object.getPrototypeOf(value)===C.prototype);print(value.message==='value');print(Error.isError(value));
 var descriptor=Object.getOwnPropertyDescriptor(value,'message');print(descriptor.writable && descriptor.configurable && !descriptor.enumerable);
 if(C===SuppressedError){print(value.error===17 && value.suppressed===19 && !Object.hasOwn(value,'cause'));}else{print(value.cause===marker);}
 var reason={}, calls=0, message={toString(){calls++;return 'unused';}}, target=new Proxy(function NewTarget(){},{get(t,k,r){if(k==='prototype')throw reason;return Reflect.get(t,k,r);}});
 try{Reflect.construct(C,argumentsFor(C,message,options,[]),target);print(false);}catch(e){print(e===reason && calls===0);}
 var log=[], reason={}, target=new Proxy(function NewTarget(){},{get(t,k,r){if(k==='prototype')log.push('prototype');return Reflect.get(t,k,r);}}), message={toString(){log.push('message');throw reason;}};
 try{Reflect.construct(C,argumentsFor(C,message,options,[]),target);print(false);}catch(e){print(e===reason && log.join('|')==='prototype|message');}
 class Derived extends C {};var value=Reflect.construct(C,argumentsFor(C,'derived',{},[]),Derived);print(value instanceof Derived && Error.isError(value));
}
var custom={}, reentrant=0, target=new Proxy(function Target(){},{get(t,k,r){if(k==='prototype'){reentrant++;new Error('inner');$262.gc();return custom;}return Reflect.get(t,k,r);}});
var value=Reflect.construct(Error,['outer'],target);print(Object.getPrototypeOf(value)===custom && reentrant===1 && Error.isError(value));
var realm=$262.createRealm(), foreign=realm.global, intrinsic=foreign.Error.prototype, foreignType=foreign.TypeError.prototype;
var Target=foreign.Function('');Target.prototype=1;foreign.Error=function Replaced(){throw 'wrong';};
var value=Reflect.construct(Error,['foreign'],Target);print(Object.getPrototypeOf(value)===intrinsic && value.message==='foreign');
var value=Reflect.construct(TypeError,['foreign'],Target.bind(null));print(Object.getPrototypeOf(value)===foreignType);
var cause={}, E=Error;Error=function(){throw 'replaced';};try{null.x;}catch(e){print(e instanceof TypeError);}Error=E;
"#;

#[test]
fn regression_error_constructors_resolve_prototype_before_message_and_cause() {
    let source = ERROR_CONSTRUCTORS_RESOLVE_PROTOTYPE_BEFORE_MESSAGE_AND_CAUSE_PROGRAM;
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        let program = compile(source, "error-construction-order.js").unwrap();
        let path = std::env::temp_dir().join(format!(
            "quench-error-construction-order-{}",
            std::process::id()
        ));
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
                    "true", "true", "true", "true", "true", "true", "true", "true", "true", "true",
                    "true", "true", "true", "true", "true", "true", "true", "true", "true", "true",
                    "true", "true", "true", "true", "true", "true", "true", "true", "true", "true",
                    "true", "true", "true", "true", "true", "true", "true", "true", "true", "true",
                    "true", "true", "true", "true", "true", "true", "true", "true", "true", "true",
                    "true", "true", "true", "true", "true"
                ]
            );
        }
    }
}

const ERROR_BRAND_IS_NOT_A_GUEST_PROPERTY_PROGRAM: &str = r#"
            var marker = '\0quench:error-brand';
            var forged = {[marker]: true};
            print(Error.isError(forged));
            print(Object.prototype.toString.call(forged));
            var error = new Error('real');
            print(Object.hasOwn(error, marker));
            error[marker] = false;
            print(Error.isError(error));
            print(Object.prototype.toString.call(error));
            delete error[marker];
            print(Error.isError(error));
            print(Error.isError(Object.create(error)));
            print(Error.isError(Error.prototype));
            var traps = 0;
            var proxy = new Proxy(error, {get() {traps++; throw 'get';}, getOwnPropertyDescriptor() {traps++; throw 'descriptor';}});
            print(Error.isError(proxy));
            var revoked = Proxy.revocable(error, {}); revoked.revoke();
            print(Error.isError(revoked.proxy)); print(traps);
            class Custom extends Error {}
            var custom = new Custom('subclass');
            Object.setPrototypeOf(custom, null);
            $262.gc(); print(Error.isError(custom)); print(Error.isError(error));
            error[Symbol.toStringTag] = 'Custom';
            print(Object.prototype.toString.call(error));
            for (var constructor of [Error, EvalError, RangeError, ReferenceError, SyntaxError, TypeError, URIError])
                print(Error.isError(new constructor('native')));
            print(Error.isError(new AggregateError([], 'aggregate')));
            print(Error.isError(new SuppressedError(1, 2, 'suppressed')));
            try {null.value;} catch (caught) {print(Error.isError(caught));}
            "#;

#[test]
fn regression_error_brand_is_not_a_guest_property() {
    assert_output_in_execution_modes(
        ERROR_BRAND_IS_NOT_A_GUEST_PROPERTY_PROGRAM,
        &[
            "false",
            "[object Object]",
            "false",
            "true",
            "[object Error]",
            "true",
            "false",
            "false",
            "false",
            "false",
            "0",
            "true",
            "true",
            "[object Custom]",
            "true",
            "true",
            "true",
            "true",
            "true",
            "true",
            "true",
            "true",
            "true",
            "true",
        ],
    );
}

#[test]
fn regression_error_brand_survives_realms_and_aggregate_jobs() {
    assert_output_in_execution_modes(
        r#"
            var foreign = $262.createRealm().global;
            var error = new foreign.Error('foreign');
            print(Error.isError(error)); print(foreign.Error.isError(new Error('local')));
            print(Error.isError(new Proxy(error, {})));
            var stack = Object.getOwnPropertyDescriptor(new Error(), 'stack').get;
            print(stack.call({'\0quench:error-brand':true}) === undefined);
            error['\0quench:error-brand'] = false;
            $262.gc(); print(stack.call(error).split('\n')[0]);
            Promise.any([]).catch(function(error) {
                print(Error.isError(error)); print(Object.hasOwn(error, '\0quench:error-brand'));
                error['\0quench:error-brand'] = false;
                $262.gc(); print(Error.isError(error)); print(Object.prototype.toString.call(error));
            });
            for (var value of [Object('s'), Object(1), Object(true), Object(1n), Object(Symbol()), [], function() {}])
                print(Error.isError(value));
            "#,
        &[
            "true",
            "true",
            "false",
            "true",
            "Error: foreign",
            "false",
            "false",
            "false",
            "false",
            "false",
            "false",
            "false",
            "true",
            "false",
            "true",
            "[object Error]",
        ],
    );
}

#[test]
fn regression_error_stack_setter_uses_captured_records() {
    assert_output_in_execution_modes(
        r#"
            print(Object.getOwnPropertyDescriptor(Error.prototype, 'stack') === undefined);
            var target = new Error('original');
            var setter = Object.getOwnPropertyDescriptor(target, 'stack').set;
            var reads = 0;
            Object.defineProperty(globalThis, 'Error', {get() {reads++; $262.gc(); throw 'replaced Error';}, configurable:true});
            print(setter.call(target, 'saved') === undefined);
            $262.gc(); print(target.stack);
            var d = Object.getOwnPropertyDescriptor(target, 'stack');
            print(typeof d.get); print(typeof d.set); print(d.enumerable); print(d.configurable);
            setter.call(target, 1); print(target.stack); print(reads);
            "#,
        &[
            "true", "true", "saved", "function", "function", "false", "true", "1", "0",
        ],
    );
}

#[test]
fn regression_error_stack_setter_ignores_uncaptured_receivers() {
    assert_output_in_execution_modes(
        r#"
            var setter = Object.getOwnPropertyDescriptor(new Error(), 'stack').set;
            var data = {stack:'old'};
            var observed = false;
            var accessor = {set stack(v) {observed = true;}};
            setter.call(data, 'updated'); print(data.stack);
            setter.call(accessor, 'ignored'); print(observed);
            var trace = [];
            var proxy = new Proxy({}, {
                getOwnPropertyDescriptor(t,k) {trace.push('get'); return Reflect.getOwnPropertyDescriptor(t,k);},
                defineProperty(t,k,d) {trace.push('define'); return Reflect.defineProperty(t,k,d);}
            });
            setter.call(proxy, 'ignored'); print(trace.length);
            var foreign = $262.createRealm().global;
            var target = new foreign.Error('foreign');
            var foreignSetter = Object.getOwnPropertyDescriptor(target, 'stack').set;
            Object.defineProperty(foreign, 'Error', {get() {$262.gc(); throw 'foreign Error';}, configurable:true});
            foreignSetter.call(target, 'saved'); $262.gc(); print(target.stack);
            setter.call(target, 'shared'); print(target.stack);
            "#,
        &["old", "false", "0", "saved", "shared"],
    );
}

const AGGREGATE_ERROR_PRESERVES_EFFECT_ORDER_PROGRAM: &str = r#"
            var log = [];
            var prototype = {};
            var target = new Proxy(function Other() {}, {get(object, key, receiver) {
                if (key === 'prototype') {log.push('prototype'); $262.gc(); return prototype;}
                return Reflect.get(object, key, receiver);
            }});
            var cause = {marker: 7};
            var options = new Proxy({}, {
                has(object, key) {log.push('has'); $262.gc(); return true;},
                get(object, key) {log.push('cause'); $262.gc(); return cause;}
            });
            var source = {get [Symbol.iterator]() {log.push('iterator'); $262.gc(); return function() {
                var index = 0;
                return {next() {log.push('next'); $262.gc(); return index++ ? {done: true} : {value: {rank: 1}, done: false};}};
            };}};
            var message = {toString() {log.push('message'); $262.gc(); return 'message';}};
            var error = Reflect.construct(AggregateError, [source, message, options], target);
            print(log.join(','));
            print(Object.getPrototypeOf(error) === prototype);
            print(error.cause === cause);
            print(error.errors[0].rank);
            for (var key of ['message', 'cause', 'errors']) {
                var descriptor = Object.getOwnPropertyDescriptor(error, key);
                print(descriptor.writable && descriptor.configurable && !descriptor.enumerable);
            }
            var SavedAggregateError = AggregateError;
            AggregateError = function Poison() {};
            function InvalidPrototypeTarget() {}
            InvalidPrototypeTarget.prototype = null;
            var fallback = Reflect.construct(SavedAggregateError, [[]], InvalidPrototypeTarget);
            print(Object.getPrototypeOf(fallback) === SavedAggregateError.prototype);
            AggregateError = SavedAggregateError;
            for (var mode of ['spread', 'aggregate']) {
                for (var phase of ['next', 'done', 'value']) {
                    var marker = {};
                    var closed = 0;
                    var source = {[Symbol.iterator]() {return {
                        next() {
                            if (phase === 'next') throw marker;
                            return {get done() {if (phase === 'done') throw marker; return false;}, get value() {throw marker;}};
                        },
                        return() {closed++; return {};}
                    };}};
                    try {if (mode === 'spread') [...source]; else new AggregateError(source);}
                    catch (error) {print(error === marker);}
                    print(closed);
                }
            }
            "#;

#[test]
fn regression_aggregate_error_preserves_effect_order() {
    assert_output_in_execution_modes(
        AGGREGATE_ERROR_PRESERVES_EFFECT_ORDER_PROGRAM,
        &[
            "prototype,message,has,cause,iterator,next,next",
            "true",
            "true",
            "1",
            "true",
            "true",
            "true",
            "true",
            "true",
            "0",
            "true",
            "0",
            "true",
            "0",
            "true",
            "0",
            "true",
            "0",
            "true",
            "0",
        ],
    );
}

#[test]
fn regression_error_bootstrap_preserves_global_binding_order() {
    assert_output_in_execution_modes(
        "print(Object.getOwnPropertyNames(globalThis).filter(name => ['Object', 'Date', 'RangeError', 'RegExp'].includes(name)).join(','));",
        &["Object,Date,RangeError,RegExp"],
    );
}

const STACK_ERRORS_PRESERVE_REALM_INTRINSICS_THROUGH_COLLECTION_PROGRAM: &str = r#"
                    print($262.gc.name);
                    print($262.gc.length);
                    var retained = [{ answer: 42 }, /x/];
                    $262.gc();
                    print(retained[0].answer);
                    print(retained[1].test('x'));
                    var intrinsic = RangeError;
                    Object.defineProperty(globalThis, 'RangeError', {
                      get: function () { throw 'guest getter ran'; }, configurable: true
                    });
                    function f() { f(); }
                    try { f(); } catch (error) {
                      print(Object.getPrototypeOf(error) === intrinsic.prototype);
                      var descriptor = Object.getOwnPropertyDescriptor(error, 'message');
                      print(descriptor.value);
                      print(descriptor.writable && !descriptor.enumerable && descriptor.configurable);
                    }
                    var realm = $262.createRealm();
                    var foreignRangeError = realm.global.RangeError;
                    var foreign = realm.evalScript('(function f() { f(); })');
                    realm.evalScript('RangeError = undefined');
                    realm.gc();
                    try { foreign(); } catch (error) {
                      print(Object.getPrototypeOf(error) === foreignRangeError.prototype);
                      print(error.message);
                    }
                    "#;

#[test]
fn regression_stack_errors_preserve_realm_intrinsics_through_collection() {
    std::thread::Builder::new()
        .name("recursion-realm-regression".into())
        .stack_size(quench_runtime::WORKER_STACK_SIZE)
        .spawn(|| {
            assert_output_in_execution_modes(
                STACK_ERRORS_PRESERVE_REALM_INTRINSICS_THROUGH_COLLECTION_PROGRAM,
                &[
                    "gc",
                    "0",
                    "42",
                    "true",
                    "true",
                    "Maximum call stack size exceeded",
                    "true",
                    "true",
                    "Maximum call stack size exceeded",
                ],
            );
        })
        .unwrap()
        .join()
        .unwrap();
}
