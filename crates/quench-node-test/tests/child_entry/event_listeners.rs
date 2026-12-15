//! Node child-process conformance tests: event listeners.

use super::*;
regression!(events_listener_count_preserves_target_branding_and_method_dispatch);

const EVENT_LISTENER_LIMITS_SHARE_DEFAULTS_AND_MATCH_TARGET_SYMBOLS_AND_ERRORS_SOURCE: &str = r#"
const EE=require('events'),{getMaxListeners,setMaxListeners}=EE;const result=[];
const emitter=new EE(),target=new EventTarget(),signal=new AbortController().signal;
result.push(EE.defaultMaxListeners,emitter.getMaxListeners(),getMaxListeners(emitter),getMaxListeners(target),getMaxListeners(signal));
EE.defaultMaxListeners=7;
result.push(new EE().getMaxListeners(),getMaxListeners(new EventTarget()),getMaxListeners(target),getMaxListeners(new AbortController().signal));
result.push(emitter.setMaxListeners(Infinity)===emitter,String(getMaxListeners(emitter)));
result.push(setMaxListeners(3,emitter,target,signal)===undefined,getMaxListeners(emitter),getMaxListeners(target),getMaxListeners(signal));
setMaxListeners(5);result.push(EE.defaultMaxListeners,new EE().getMaxListeners(),getMaxListeners(new EventTarget()),getMaxListeners(new AbortController().signal));
const fake={getMaxListeners(){throw Error('must not delegate')},_maxListeners:13};result.push(getMaxListeners(fake));
const key=EE.kMaxEventTargetListeners;result.push(typeof key,Symbol.keyFor(key)===undefined,getMaxListeners({[key]:42}));
const marker={},branded={constructor:{[Symbol.for('nodejs.event_target')]:true}};setMaxListeners(9,branded);result.push(getMaxListeners(branded));
for(const value of [NaN,-1,-4294967297,undefined,null,'x',{},false,0n]){
 for(const action of [()=>emitter.setMaxListeners(value),()=>{EE.defaultMaxListeners=value}]){
  try{action();result.push('accepted')}catch(error){result.push([error.name,error.code,error.message])}
 }
}
for(const value of [undefined,null,1,{}]){try{getMaxListeners(value)}catch(error){result.push([error.name,error.code])}}
for(const name of ['defaultMaxListeners','kMaxEventTargetListeners','kMaxEventTargetListenersWarned']){
 const descriptor=Object.getOwnPropertyDescriptor(EE,name);result.push([name,descriptor.enumerable,descriptor.configurable,descriptor.writable??null]);
}
let gets=0,calls=[];const custom={get setMaxListeners(){gets++;return function(n){calls.push([this===custom,n])}}};setMaxListeners(11,custom);result.push(gets,calls);
const throws={get setMaxListeners(){throw marker}};try{setMaxListeners(11,throws)}catch(error){result.push(error===marker)}
for(const target of [Object.freeze(new EE()),Object.freeze(new EventTarget()),new Proxy(new EventTarget(),{set(){return false}})]){
 try{setMaxListeners(7,target);result.push('accepted')}catch(error){result.push(error.name)}
}

console.log(JSON.stringify(result));
"#;

#[test]
fn event_listener_limits_share_defaults_and_match_target_symbols_and_errors() {
    const SOURCE: &str =
        EVENT_LISTENER_LIMITS_SHARE_DEFAULTS_AND_MATCH_TARGET_SYMBOLS_AND_ERRORS_SOURCE;
    assert!(!compare_node_source_within(SOURCE, &[], Duration::from_secs(5))[0].stdout.is_empty());
}

#[test]
fn event_listener_warnings_preserve_error_identity_types_and_once_delivery() {
    const SOURCE: &str = r#"
const EE=require('events');const result=[],warnings=[];
const supplied=new Error('supplied');supplied.tag=7;
const emitter=new EE();emitter.setMaxListeners(1);const type=Symbol('event');
process.on('warning',warning=>{
 if(warning===supplied){warnings.push(['supplied',warning.tag]);return}
 warnings.push([warning.name,warning.emitter===emitter,warning.type===type,warning.count,warning.message]);
});
const OriginalError=globalThis.Error;globalThis.Error=class Replacement{};process.emitWarning(supplied);globalThis.Error=OriginalError;
emitter.on(type,()=>{});emitter.on(type,()=>{});result.push(emitter._events[type].warned);
emitter.on(type,()=>{});result.push(emitter._events[type].warned,warnings.length);
setImmediate(()=>{result.push(warnings);console.log(JSON.stringify(result))});
"#;
    assert!(!compare_node_source_within(
        SOURCE,
        &["--no-warnings"],
        Duration::from_secs(5))[0].stdout.is_empty(),
    );
}

#[test]
fn warning_options_validation_and_deprecation_delivery_match_node() {
    const SOURCE: &str = r#"
const result=[],warnings=[];let thrown;
process.on('warning',warning=>warnings.push([warning.name,warning.message,warning.code??null,warning.detail??null]));
const supplied=new Error('deferred');supplied.name='DeprecationWarning';
process.on('uncaughtException',error=>{result.push(['thrown',error===supplied]);process.throwDeprecation=false});
for(const [warning,type,code] of [[undefined,undefined,undefined],[{},undefined,undefined],['x',null,undefined],['x',1,undefined],['x',[],undefined],['x','Warning',3],[new Error('x'),'Warning',3],['x',{type:3},undefined]]){
 try{process.emitWarning(warning,type,code);result.push('accepted')}catch(error){result.push([error.name,error.code,error.message])}
}
const getters=[];process.emitWarning('object',{get ctor(){getters.push('ctor')},get code(){getters.push('code');return 'CODE'},get detail(){getters.push('detail');return 'detail'},get type(){getters.push('type');return 'Custom'}});
result.push(getters);
process.emitWarning('function',function CustomName(){});
process.emitWarning('empty',{type:''});
process.noDeprecation=true;process.emitWarning('ignored','DeprecationWarning',1);process.emitWarning(supplied);process.noDeprecation=false;
process.throwDeprecation=true;process.emitWarning(supplied);result.push(['sync',warnings.length]);
setImmediate(()=>{result.push(warnings);console.log(JSON.stringify(result))});
"#;
    assert!(!compare_node_source_within(
        SOURCE,
        &["--no-warnings"],
        Duration::from_secs(5))[0].stdout.is_empty(),
    );
}

#[test]
fn dom_event_phase_constants_match_node_descriptors() {
    const SOURCE: &str = r#"
const result=[];
for(const name of ['NONE','CAPTURING_PHASE','AT_TARGET','BUBBLING_PHASE']){const d=Object.getOwnPropertyDescriptor(Event,name);result.push([name,d.value,d.writable,d.enumerable,d.configurable,Object.getOwnPropertyDescriptor(Event.prototype,name)===undefined]);}
const event=new Event('phase');result.push(event.NONE,event.CAPTURING_PHASE,event.AT_TARGET,event.BUBBLING_PHASE);
console.log(JSON.stringify(result));
"#;
    assert!(!compare_node_source_within(SOURCE, &[], Duration::from_secs(5))[0].stdout.is_empty());
}
regression!(borrowed_emit_and_domain_errors_preserve_original_values);
regression!(static_event_listeners_project_records_and_delegate_public_hooks);
regression!(error_monitors_use_public_emit_and_capture_listener_mutations);
regression!(native_timer_duration_coercion_warning_policy_and_overflow_delay_match_node);
regression!(native_buffer_constructor_preserves_calls_species_original_methods_and_warning_identity);
regression!(native_buffer_of_avoids_legacy_warnings_and_preserves_original_coercions);

#[test]
fn domain_sdk_owns_emitter_association_without_compatibility_global() {
    compare_node_file_source_with_args(
        include_str!("../../node-tests/test-domain-source-emitter-policy.js"),
        &["--no-warnings", "--expose-internals"],
    );
}
