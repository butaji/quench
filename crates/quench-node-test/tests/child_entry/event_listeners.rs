//! Node child-process conformance tests: event listeners.

use super::*;

#[test]
fn events_listener_count_preserves_target_branding_and_method_dispatch() {
    const SOURCE: &str = r#"
const {listenerCount}=require('events');const result=[];
const key=Symbol.for('nodejs.event_target');
const target=new EventTarget(), fn=()=>{};
target.addEventListener('x',fn);target.addEventListener('x',fn);
target.addEventListener('x',()=>{}, {once:true});
result.push(listenerCount(target,'x'));target.dispatchEvent(new Event('x'));
result.push(listenerCount(target,'x'));target.removeEventListener('x',fn);
result.push(listenerCount(target,'x'));
target.addEventListener('0',fn);result.push(listenerCount(target,0),listenerCount(target,'0'));
class Derived extends EventTarget {}result.push(listenerCount(new Derived(),'x'));
result.push(listenerCount(Object.create(EventTarget.prototype),'x'));
result.push(listenerCount({constructor:{[key]:true}},'x'));
const controller=new AbortController();controller.signal.addEventListener('abort',fn);
result.push(controller.signal instanceof EventTarget,listenerCount(controller.signal,'abort'));
controller.signal.removeEventListener('abort',fn);result.push(listenerCount(controller.signal,'abort'));
for(const onabort of [fn,null,{},fn]){controller.signal.onabort=onabort;result.push(listenerCount(controller.signal,'abort'));}
let gets=0;const delegated={get listenerCount(){gets++;return function(event){return [this===delegated,event,arguments.length]}}};
result.push(listenerCount(delegated,'y'),gets);
const marker={};try{listenerCount({get listenerCount(){throw marker}},'x')}catch(error){result.push(error===marker)}
for(const value of [{},null,undefined])try{listenerCount(value,'x')}catch(error){result.push([error.name,error.code??null])}
target.constructor={};try{listenerCount(target,'x')}catch(error){result.push([error.name,error.code])}
const constructor=EventTarget;globalThis.EventTarget=function(){};
result.push(listenerCount(new constructor(),'x'));
console.log(JSON.stringify(result));
"#;
    let observations = ["node", env!("CARGO_BIN_EXE_run-parallel")].map(|executable| {
        let mut command = Command::new(executable);
        command.args(["-e", SOURCE]);
        if executable != "node" {
            command.env(quench::shared_run::CHILD_RUNNER_ENV, "1");
        }
        quench_node_test::case_process::observe_command(command, Duration::from_secs(5)).unwrap()
    });
    for observation in &observations {
        assert!(!observation.timed_out);
        assert_eq!(
            observation.exit_code,
            Some(0),
            "{}",
            String::from_utf8_lossy(&observation.stderr)
        );
        assert!(observation.stderr.is_empty());
        assert!(!observation.stdout.is_empty());
    }
    assert_eq!(observations[0].stdout, observations[1].stdout);
}

#[test]
fn event_listener_limits_share_defaults_and_match_target_symbols_and_errors() {
    const SOURCE: &str = r#"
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
    let observations = ["node", env!("CARGO_BIN_EXE_run-parallel")].map(|executable| {
        let mut command = Command::new(executable);
        command.args(["-e", SOURCE]);
        if executable != "node" {
            command.env(quench::shared_run::CHILD_RUNNER_ENV, "1");
        }
        quench_node_test::case_process::observe_command(command, Duration::from_secs(5)).unwrap()
    });
    for observation in &observations {
        assert!(!observation.timed_out);
        assert_eq!(
            observation.exit_code,
            Some(0),
            "{}",
            String::from_utf8_lossy(&observation.stderr)
        );
        assert!(observation.stderr.is_empty());
        assert!(!observation.stdout.is_empty());
    }
    assert_eq!(
        String::from_utf8_lossy(&observations[0].stdout),
        String::from_utf8_lossy(&observations[1].stdout)
    );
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
    let observations = ["node", env!("CARGO_BIN_EXE_run-parallel")].map(|executable| {
        let mut command = Command::new(executable);
        command.args(["--no-warnings", "-e", SOURCE]);
        if executable != "node" {
            command.env(quench::shared_run::CHILD_RUNNER_ENV, "1");
        }
        quench_node_test::case_process::observe_command(command, Duration::from_secs(5)).unwrap()
    });
    for observation in &observations {
        assert!(!observation.timed_out);
        assert_eq!(
            observation.exit_code,
            Some(0),
            "{}",
            String::from_utf8_lossy(&observation.stderr)
        );
        assert!(observation.stderr.is_empty());
        assert!(!observation.stdout.is_empty());
    }
    assert_eq!(
        String::from_utf8_lossy(&observations[0].stdout),
        String::from_utf8_lossy(&observations[1].stdout)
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
    let observations = ["node", env!("CARGO_BIN_EXE_run-parallel")].map(|executable| {
        let mut command = Command::new(executable);
        command.args(["--no-warnings", "-e", SOURCE]);
        if executable != "node" {
            command.env(quench::shared_run::CHILD_RUNNER_ENV, "1");
        }
        quench_node_test::case_process::observe_command(command, Duration::from_secs(5)).unwrap()
    });
    for observation in &observations {
        assert!(!observation.timed_out);
        assert_eq!(
            observation.exit_code,
            Some(0),
            "{}",
            String::from_utf8_lossy(&observation.stderr)
        );
        assert!(observation.stderr.is_empty());
        assert!(!observation.stdout.is_empty());
    }
    assert_eq!(
        String::from_utf8_lossy(&observations[0].stdout),
        String::from_utf8_lossy(&observations[1].stdout)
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
    let observations = ["node", env!("CARGO_BIN_EXE_run-parallel")].map(|executable| {
        let mut command = Command::new(executable);
        command.args(["-e", SOURCE]);
        if executable != "node" {
            command.env(quench::shared_run::CHILD_RUNNER_ENV, "1");
        }
        quench_node_test::case_process::observe_command(command, Duration::from_secs(5)).unwrap()
    });
    for observation in &observations {
        assert!(!observation.timed_out);
        assert_eq!(
            observation.exit_code,
            Some(0),
            "{}",
            String::from_utf8_lossy(&observation.stderr)
        );
        assert!(observation.stderr.is_empty());
        assert!(!observation.stdout.is_empty());
    }
    assert_eq!(
        String::from_utf8_lossy(&observations[0].stdout),
        String::from_utf8_lossy(&observations[1].stdout)
    );
}

#[test]
fn borrowed_emit_and_domain_errors_preserve_original_values() {
    const SOURCE: &str = r#"
const assert=require('assert'),{EventEmitter}=require('events');
const marker=new Error('borrowed');const bare=Object.create(null);
try{EventEmitter.prototype.emit.call(bare,'error',marker);throw 'missing error'}catch(error){assert.strictEqual(error,marker)}
assert.strictEqual(Object.hasOwn(bare,'_events'),false);
assert.strictEqual(EventEmitter.prototype.emit.call({},'unused'),false);
const domain=require('domain'),result=[];
for(const value of [undefined,null,false,0,'',42,'fortytwo',true,marker]){
 const emitter=new EventEmitter(),owner=domain.create();owner.add(emitter);
 owner.on('error',error=>{
  result.push(value?error===value:error instanceof Error);
  if(!value)result.push(error.code,error.message);
  if(error&&typeof error==='object')result.push(error.domain===owner,error.domainEmitter===emitter,error.domainThrown===false,Object.getOwnPropertyDescriptor(error,'domain').enumerable===false);
 });emitter.emit('error',value);
}
console.log(JSON.stringify(result));
"#;
    let observations = ["node", env!("CARGO_BIN_EXE_run-parallel")].map(|executable| {
        let mut command = Command::new(executable);
        command.args(["-e", SOURCE]);
        if executable != "node" {
            command.env(quench::shared_run::CHILD_RUNNER_ENV, "1");
        }
        quench_node_test::case_process::observe_command(command, Duration::from_secs(5)).unwrap()
    });
    for observation in &observations {
        assert!(!observation.timed_out);
        assert_eq!(
            observation.exit_code,
            Some(0),
            "{}",
            String::from_utf8_lossy(&observation.stderr)
        );
        assert!(observation.stderr.is_empty());
    }
    assert_eq!(observations[0].stdout, observations[1].stdout);
}

#[test]
fn static_event_listeners_project_records_and_delegate_public_hooks() {
    const SOURCE: &str = r#"
const assert=require('assert'),{EventEmitter,getEventListeners}=require('events');
function a(){}function b(){}
for(const target of [new EventEmitter(),new EventTarget()]){
 const add=target.on||target.addEventListener,remove=target.off||target.removeEventListener;
 add.call(target,'x',a);add.call(target,'x',b);
 const snapshot=getEventListeners(target,'x');assert.deepStrictEqual(snapshot,[a,b]);
 snapshot.length=0;assert.deepStrictEqual(getEventListeners(target,'x'),[a,b]);
 remove.call(target,'x',a);assert.deepStrictEqual(getEventListeners(target,'x'),[b]);
 assert.deepStrictEqual(getEventListeners(target,'absent'),[]);
}
const calls=[],original={get listeners(){calls.push('get');return function(type){calls.push(this===original,type);return 42}}};
assert.strictEqual(getEventListeners(original,'custom'),42);
console.log(JSON.stringify([getEventListeners.name,getEventListeners.length,calls]));
"#;
    let observations = ["node", env!("CARGO_BIN_EXE_run-parallel")].map(|executable| {
        let mut command = Command::new(executable);
        command.args(["-e", SOURCE]);
        if executable != "node" {
            command.env(quench::shared_run::CHILD_RUNNER_ENV, "1");
        }
        quench_node_test::case_process::observe_command(command, Duration::from_secs(5)).unwrap()
    });
    for observation in &observations {
        assert!(!observation.timed_out);
        assert_eq!(
            observation.exit_code,
            Some(0),
            "{}",
            String::from_utf8_lossy(&observation.stderr)
        );
        assert!(observation.stderr.is_empty());
    }
    assert_eq!(observations[0].stdout, observations[1].stdout);
}

#[test]
fn error_monitors_use_public_emit_and_capture_listener_mutations() {
    const SOURCE: &str = r#"
const assert=require('assert'),{EventEmitter,errorMonitor}=require('events'),result=[];
const emitter=new EventEmitter(),original=emitter.emit,marker=new Error('original');
emitter.emit=function(type,...args){result.push(typeof type);return original.call(this,type,...args)};
emitter.on(errorMonitor,error=>{assert.strictEqual(error,marker);result.push('monitor');emitter.on('error',error=>{assert.strictEqual(error,marker);result.push('handler')})});
assert.strictEqual(emitter.emit('error',marker),true);
let reads=0;const borrowed=Object.create(EventEmitter.prototype),records={error:error=>assert.strictEqual(error,marker)};
Object.defineProperty(borrowed,'_events',{get(){reads++;return records}});
assert.strictEqual(borrowed.emit('error',marker),true);assert.strictEqual(reads,1);
const replaced=new EventEmitter();replaced.on(errorMonitor,()=>{replaced._events={error:()=>{throw 'wrong replacement handler'}}});
assert.throws(()=>replaced.emit('error',marker),error=>error===marker);
console.log(JSON.stringify(result));
"#;
    let observations = ["node", env!("CARGO_BIN_EXE_run-parallel")].map(|executable| {
        let mut command = Command::new(executable);
        command.args(["-e", SOURCE]);
        if executable != "node" {
            command.env(quench::shared_run::CHILD_RUNNER_ENV, "1");
        }
        quench_node_test::case_process::observe_command(command, Duration::from_secs(5)).unwrap()
    });
    for observation in &observations {
        assert!(!observation.timed_out);
        assert_eq!(
            observation.exit_code,
            Some(0),
            "{}",
            String::from_utf8_lossy(&observation.stderr)
        );
        assert!(observation.stderr.is_empty());
    }
    assert_eq!(observations[0].stdout, observations[1].stdout);
}

#[test]
fn native_timer_duration_coercion_warning_policy_and_overflow_delay_match_node() {
    compare_node_stream_source(
        r#"
"use strict";
const out=[],log=[],noop=()=>{};
process.emitWarning=function(message,name){out.push([this===process,arguments.length,message,name]);};
globalThis.String=()=>"wrong conversion";
for(const delay of [undefined,null,0,false,NaN,NaN,-1,-2,Infinity,2147483648,2147483647,'0x10']) { const t=setTimeout(noop,delay);clearTimeout(t); }
const delay={ [Symbol.toPrimitive](hint){log.push(hint);return 0;} };clearInterval(setInterval(noop,delay));out.push(log);
const marker={};try{setTimeout(noop,{[Symbol.toPrimitive](){throw marker;}});}catch(error){out.push(error===marker);}
for(const delay of [Symbol('x'),1n]) {try{setTimeout(noop,delay);}catch(error){out.push(error.name);}}
process.emitWarning=()=>{throw marker;};try{setTimeout(noop,Infinity);}catch(error){out.push(error===marker);}
let fired=false;process.emitWarning=()=>{};setTimeout(()=>{fired=true;},2147483648);setTimeout(()=>{out.push(fired);console.log(JSON.stringify(out));},30);
"#,
    );
}

#[test]
fn native_buffer_constructor_preserves_calls_species_original_methods_and_warning_identity() {
    compare_node_stream_source(
        r#"
'use strict';
const {Buffer:B}=require('buffer'),out=[],warnings=[];
const originalWarning=process.emitWarning;process.emitWarning=function(...args){warnings.push([this===process,args]);};
const p=Object.getOwnPropertyDescriptor(B,'prototype'),s=Object.getOwnPropertyDescriptor(B,Symbol.species);
out.push([B.name,B.length,p.writable,p.enumerable,p.configurable,Object.getPrototypeOf(B)===Uint8Array,B.prototype.constructor===B,B[Symbol.species]===B,B[Symbol.species].name,B[Symbol.species].prototype===B.prototype,s.enumerable,s.configurable,s.get.name,s.get.length,Object.hasOwn(s.get,'prototype')]);
for(const args of [[3],['abc'],[[1,2,255]],[new ArrayBuffer(5),1,3]])for(const construct of [false,true]){
 const value=construct?new B(...args):B(...args);out.push([construct,Array.from(value),value instanceof B,value instanceof Uint8Array,value.constructor===B,B.isBuffer(value)]);
}
try{new B(42,'utf8');}catch(e){out.push([e.name,e.code,e.message]);}
class Derived extends B{}const derived=new Derived([4,5]);out.push([derived instanceof Derived,derived instanceof B,derived.constructor===B,Array.from(derived)]);
const marker={},from=B.from,alloc=B.alloc;
B.from=function(...args){out.push(['from',this===B,args.length,args[0],args[1],args[2]]);return marker;};out.push(B('input','utf8',2)===marker,new B('input')===marker);B.from=from;
B.alloc=function(...args){out.push(['alloc',this===B,args]);return marker;};out.push(B(3)===marker,new B(3)===marker);B.alloc=alloc;
const real=B.from([1]);Object.defineProperty(B,Symbol.hasInstance,{configurable:true,value(value){out.push(['membership',this===B,value===real]);return true;}});out.push(B.isBuffer(real));delete B[Symbol.hasInstance];
const identity=B.isBuffer;out.push([identity.name,identity.length,Object.hasOwn(identity,'prototype')]);
process.emitWarning=originalWarning;out.push(warnings);console.log(JSON.stringify(out));
"#,
    );
}

#[test]
fn native_buffer_of_avoids_legacy_warnings_and_preserves_original_coercions() {
    compare_node_stream_source(
        r#"
 'use strict';
const B=require('buffer').Buffer,out=[],warnings=[];
process.emitWarning=(...args)=>warnings.push(args);
const f=B.of,d=Object.getOwnPropertyDescriptor(B,'of');
out.push([f.name,f.length,Object.hasOwn(f,'prototype'),d.writable,d.enumerable,d.configurable]);
for(const args of [[],[0,1],[-1,256,257,1.9,NaN,Infinity,undefined,null,'3']]){
 const v=f.call(function(){throw new Error('wrong receiver')},...args);out.push([Array.from(v),v.constructor===B,B.isBuffer(v)]);
}
const hooks=[];const a={valueOf(){hooks.push('a');return 260}},b={valueOf(){hooks.push('b');return -2}};
out.push(Array.from(f(a,b)),hooks);
for(const v of [1n,Symbol('x')])try{f(v)}catch(e){out.push([e.name,e.message])}
try{new f(1)}catch(e){out.push([e.name])}
out.push(warnings);console.log(JSON.stringify(out));
"#,
    );
}

#[test]
fn domain_sdk_owns_emitter_association_without_compatibility_global() {
    compare_node_file_source_with_args(
        include_str!("../../node-tests/test-domain-source-emitter-policy.js"),
        &["--no-warnings", "--expose-internals"],
    );
}
