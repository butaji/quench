//! Embedding API regressions: functions.

use super::*;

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
