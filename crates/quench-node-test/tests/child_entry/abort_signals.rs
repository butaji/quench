//! Node child-process conformance tests: abort signals.

use super::*;

#[test]
fn read_file_abort_and_callback_exceptions_match_node() {
    let directory = tempfile::tempdir().unwrap();
    std::fs::write(directory.path().join("small"), b"small").unwrap();
    let source = r#"const fs=require('fs'); const result=[];
for(const signal of [null,'bad',{},()=>{}]) {
  try {fs.readFile('small',{signal},()=>result.push('unexpected'));}
  catch(error){result.push([error.name,error.code,error.message]);}
}
const marker={reason:true}; const controller=new AbortController(); controller.abort(marker);
fs.readFile('small',{signal:controller.signal},function(error){'use strict';
 result.push([error.name,error.code,error.cause===marker,Object.getOwnPropertyDescriptor(error,'cause').enumerable,this===undefined]);
});
const later=new AbortController();
fs.readFile('small',{signal:later.signal},error=>result.push(['later',error.name]));
process.nextTick(()=>later.abort());
let calls=0; const thrown=new Error('callback');
process.on('uncaughtException',error=>result.push(['uncaught',error===thrown,calls]));
fs.readFile('small',function(error,data){calls++;throw thrown;});
process.on('exit',()=>console.log(JSON.stringify(result.map(value=>JSON.stringify(value)).sort())));
"#;
    let observations = ["node", env!("CARGO_BIN_EXE_run-parallel")].map(|executable| {
        let mut command = Command::new(executable);
        command.current_dir(directory.path()).args(["-e", source]);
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
fn abort_listener_disposal_and_stopped_propagation_match_node() {
    const SOURCE: &str = r#"
const assert=require('assert'),{addAbortListener,getEventListeners}=require('events');
const result=[],controller=new AbortController(),signal=controller.signal;
signal.addEventListener('abort',e=>{result.push('stop');e.stopImmediatePropagation()});
signal.addEventListener('abort',()=>result.push('ordinary'));
const disposable=addAbortListener(signal,e=>result.push('resist',e.target===signal));
assert.strictEqual(Object.getPrototypeOf(disposable),null);
assert.strictEqual(disposable[Symbol.dispose].length,0);
const removed=addAbortListener(signal,()=>result.push('removed'));removed[Symbol.dispose]();removed[Symbol.dispose]();
controller.abort();disposable[Symbol.dispose]();
const already=addAbortListener(AbortSignal.abort(),function(){'use strict';result.push('queued',this===undefined,arguments.length)});
already[Symbol.dispose]();result.push('sync');
const activeSignal=AbortSignal.abort(),EventConstructor=Event;let delivered;
const active=addAbortListener(activeSignal,function(event){'use strict';delivered=event;assert(event instanceof EventConstructor);assert.strictEqual(event.type,'abort');assert.strictEqual(event.target,activeSignal);assert.strictEqual(event.currentTarget,activeSignal);assert.strictEqual(event.isTrusted,true);result.push('active',this===undefined,arguments.length)});
globalThis.Event=function(){throw Error('public Event constructor was used')};
for(const bad of [undefined,null,{},1])assert.throws(()=>addAbortListener(bad,()=>{}),{code:'ERR_INVALID_ARG_TYPE'});
for(const bad of [undefined,null,{}])assert.throws(()=>addAbortListener(new AbortController().signal,bad),{code:'ERR_INVALID_ARG_TYPE'});
let options,removedCalls=0;const foreign={aborted:false,addEventListener(type,callback,value){options=value},removeEventListener(){removedCalls++}};
const foreignDisposable=addAbortListener(foreign,()=>{});foreignDisposable[Symbol.dispose]();foreignDisposable[Symbol.dispose]();
assert.strictEqual(Object.getPrototypeOf(options),null);assert(Object.isFrozen(options));assert.strictEqual(options.once,true);
result.push(removedCalls,Object.getOwnPropertySymbols(options).length);
queueMicrotask(()=>{globalThis.Event=EventConstructor;assert.strictEqual(delivered.currentTarget,null);active[Symbol.dispose]();console.log(JSON.stringify(result))});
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
fn abort_onabort_uses_the_ordered_handler_wrapper() {
    const SOURCE: &str = r#"
const assert=require('assert'),{getEventListeners,listenerCount}=require('events'),result=[];
const c=new AbortController(),s=c.signal;
function first(){result.push('first')}function original(){result.push('old')}function replacement(){result.push('handler')}
s.addEventListener('abort',first);s.onabort=original;
const wrapper=getEventListeners(s,'abort')[1];
assert.notStrictEqual(wrapper,original);assert.strictEqual(wrapper.name,'eventHandler');assert.strictEqual(wrapper.handler,original);
s.addEventListener('abort',()=>result.push('last'));s.onabort=replacement;
assert.strictEqual(s.onabort,replacement);assert.strictEqual(getEventListeners(s,'abort')[1],wrapper);
assert.strictEqual(wrapper.handler,replacement);c.abort();
const d=new AbortController();d.signal.onabort={handleEvent(){result.push('must not call')}};
assert.strictEqual(typeof d.signal.onabort,'object');d.abort();
const inactive=new AbortController().signal;
for(const value of [null,original,null,{},replacement,replacement,null]){
 inactive.onabort=value;result.push(listenerCount(inactive,'abort'),getEventListeners(inactive,'abort').length);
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
fn events_async_iterator_preserves_queues_cleanup_abort_and_watermarks() {
    let observations = compare_node_stream_source(
        r#"
const assert=require('assert'),{EventEmitter,on}=require('events');
(async()=>{
 const e=new EventEmitter(),flow=[];
 e.pause=()=>flow.push('pause');e.resume=()=>flow.push('resume');
 const iterator=on(e,'data',{close:['end'],highWaterMark:1,lowWaterMark:1});
 assert.strictEqual(iterator[Symbol.asyncIterator](),iterator);
 e.emit('data',1,'a');e.emit('data',2,'b');
 assert.deepStrictEqual(flow,['pause']);
 assert.deepStrictEqual(await iterator.next(),{value:[1,'a'],done:false});
 assert.deepStrictEqual(await iterator.next(),{value:[2,'b'],done:false});
 assert.deepStrictEqual(flow,['pause','resume']);
 const pending=iterator.next();e.emit('end');assert.strictEqual((await pending).done,true);
 assert.strictEqual(e.listenerCount('data')+e.listenerCount('error')+e.listenerCount('end'),0);
 const target=new EventTarget(),targetIterator=on(target,'value');
 const targetPending=targetIterator.next(),event=new Event('value');target.dispatchEvent(event);
 assert.strictEqual((await targetPending).value[0],event);await targetIterator.return();
 const controller=new AbortController();controller.signal.addEventListener('abort',event=>event.stopImmediatePropagation());
 const aborted=on(e,'data',{signal:controller.signal});
 const wait=aborted.next();controller.abort('reason');
 await assert.rejects(wait,error=>error.code==='ABORT_ERR'&&error.cause==='reason');
 assert.strictEqual((await aborted.next()).done,true);
 const failed=on(e,'data'),first=failed.next(),second=failed.next(),error=new Error('failure');
 e.emit('error',error);await assert.rejects(first,err=>err===error);
 assert.strictEqual((await second).done,true);
 const returned=on(e,'data');assert.strictEqual((await returned.return()).done,true);
 const thrown=on(e,'data');assert.strictEqual(thrown.throw(error),undefined);
 await assert.rejects(thrown.next(),err=>err===error);
 for(const options of [null,1,{highWaterMark:0},{lowWatermark:0}])assert.throws(()=>on(e,'data',options));
 controller.abort();assert.throws(()=>on(e,'data',{signal:controller.signal}),error=>error.code==='ABORT_ERR');
 assert.strictEqual(e.listenerCount('data')+e.listenerCount('error'),0);
 console.log(JSON.stringify({complete:true}));
})().catch(error=>{console.error(error);process.exitCode=1});
"#,
    );
    assert_eq!(
        String::from_utf8_lossy(&observations[1].stdout).trim(),
        r#"{"complete":true}"#
    );
}

#[test]
fn events_async_iterator_descriptor_initialization_captures_original_abort_helper() {
    let observations = compare_node_stream_source(
        r#"
const assert=require('assert'),events=require('events');
const marker={};events.addAbortListener=()=>{throw marker};
const originalPromise=globalThis.Promise,originalApply=Reflect.apply;
globalThis.Promise=function(){throw marker};Reflect.apply=()=>{throw marker};
let descriptor;
try{descriptor=Object.getOwnPropertyDescriptor(events,'on')}finally{globalThis.Promise=originalPromise;Reflect.apply=originalApply}
assert.strictEqual(typeof descriptor.value,'function');assert.strictEqual(descriptor.get,undefined);
assert.strictEqual(descriptor.writable,true);assert.strictEqual(descriptor.enumerable,true);assert.strictEqual(descriptor.configurable,true);
assert.strictEqual(descriptor.value.name,'on');assert.strictEqual(descriptor.value.length,2);
assert.strictEqual(events.on,descriptor.value);Object.freeze(events);assert.strictEqual(events.on,descriptor.value);
(async()=>{
 const controller=new AbortController();controller.signal.addEventListener('abort',event=>event.stopImmediatePropagation());
 const iterator=events.on(new events.EventEmitter(),'data',{signal:controller.signal});
 const pending=iterator.next();controller.abort('reason');
 await assert.rejects(pending,error=>error.code==='ABORT_ERR'&&error.cause==='reason');
 console.log(JSON.stringify({complete:true}));
})().catch(error=>{console.error(error);process.exitCode=1});
"#,
    );
    assert_eq!(
        String::from_utf8_lossy(&observations[1].stdout).trim(),
        r#"{"complete":true}"#
    );
}

#[test]
fn internal_abort_operation_uses_original_provider_state_reason_and_dependent_delivery() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-internal-abort-provider.js"),
        &["--no-warnings", "--expose-internals"],
    );
}

#[test]
fn abort_listener_errors_are_reported_on_ticks_without_replacing_source_errors() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-abort-listener-errors.js"),
        &["--no-warnings", "--experimental-stream-iter"],
    );
}

#[test]
fn abort_timeouts_use_original_sdk_weak_owners_and_listener_persistence() {
    compare_node_file_source_with_args(
        include_str!("../../node-tests/test-abort-timeout-native-weak-lifetime.js"),
        &["--no-warnings", "--expose-gc"],
    );
}
