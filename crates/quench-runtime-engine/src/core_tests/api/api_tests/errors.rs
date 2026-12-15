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
    assert_output_in_program_forms(
        ERROR_CONSTRUCTORS_RESOLVE_PROTOTYPE_BEFORE_MESSAGE_AND_CAUSE_PROGRAM,
        "error-construction-order.js",
        &["true"; 85],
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
