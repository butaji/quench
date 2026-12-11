//! Node child-process conformance tests: async hooks.

use super::*;

#[test]
fn exposed_async_gc_collects_targets_after_the_current_job() {
    let source = r#"(async () => {
  let weak;
  (() => { const target = {}; weak = new WeakRef(target); })();
  await gc({ execution: 'async' });
  console.log('weak', weak.deref() === undefined);

  const controller = new AbortController();
  const sourceSignal = controller.signal;
  AbortSignal.any([sourceSignal]);
  const dependentsKey = Object.getOwnPropertySymbols(sourceSignal).find(
    (key) => key.toString() === 'Symbol(kDependantSignals)',
  );
  for (let index = 0; index < 10; index++) AbortSignal.any([sourceSignal]);
  await gc({ execution: 'async' });
  await new Promise(setImmediate);
  console.log('dependents', sourceSignal[dependentsKey].size);
})().catch((error) => {
  console.error(error);
  process.exitCode = 1;
});
"#;
    compare_node_source_with_args(source, &["--no-warnings", "--expose-gc"]);
}

#[test]
fn util_custom_inspection_preserves_depth_receiver_and_hook_order() {
    const SOURCE: &str = r#"
const util=require('util'),inspect=util.inspect,key=Symbol.for('nodejs.util.inspect.custom'),result=[],calls=[];
const object={};Object.defineProperty(object,key,{value:function(depth,options,fn){calls.push([this===object,depth,options.depth,options.customInspect,fn===inspect]);return 'custom'}});
result.push(inspect(object,{depth:-1}),inspect({object},{depth:1}),inspect(object,{depth:null}));
let reads=0;const disabled={};Object.defineProperty(disabled,key,{get(){reads++;throw new Error('getter')}});
for(const customInspect of [false,0,null])result.push(inspect(disabled,{customInspect}));result.push(reads);
const returned={};Object.defineProperty(returned,key,{value(){return {value:1}}});result.push(inspect(returned,{depth:0}));
const self={value:1};Object.defineProperty(self,key,{value(){return this}});result.push(inspect(self));
function customFunction(){}customFunction[key]=()=> 'function hook';result.push(inspect(customFunction));
const error=new Error('unused');error[key]=()=> 'error hook';result.push(inspect(error));
const marker={};const getter={};Object.defineProperty(getter,'constructor',{get(){throw marker}});Object.defineProperty(getter,key,{value(){return 'no constructor getter'}});result.push(inspect(getter));
const prototype=Object.create(null);Object.defineProperty(prototype,'constructor',{value:{prototype}});let prototypeCalls=0;Object.defineProperty(prototype,key,{value(){prototypeCalls++;return 'unexpected'}});inspect(prototype);result.push(prototypeCalls);
const throwing={};Object.defineProperty(throwing,key,{value(){throw marker}});try{inspect(throwing)}catch(error){result.push(error===marker)}
const saved=inspect.custom;inspect.custom=Symbol('replacement');result.push(inspect(object));inspect.custom=saved;
console.log(JSON.stringify({result,calls}));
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
fn async_resource_hooks_preserve_scope_identity_receiver_and_destroy_order() {
    const SOURCE: &str = r#"
const assert=require('assert'),hooks=require('async_hooks'),result=[];
const outerId=hooks.executionAsyncId(),outerTrigger=hooks.triggerAsyncId(),outerResource=hooks.executionAsyncResource();let id,resource,hook;
const callbacks={init(value,type,trigger,current){if(type==='probe'){id=value;resource=current;result.push('init',this===hook,trigger,hooks.executionAsyncId()===outerId,hooks.executionAsyncResource()===outerResource)}},before(value){if(value===id)result.push('before',hooks.executionAsyncId()===id,hooks.triggerAsyncId(),hooks.executionAsyncResource()===resource)},after(value){if(value===id)result.push('after',hooks.executionAsyncId()===id)},destroy(value){if(value===id)result.push('destroy')}};
hook=hooks.createHook(callbacks);callbacks.init=()=>{throw 'callback mutation must not replace copied slot'};hook.enable();
const value=new hooks.AsyncResource('probe',{triggerAsyncId:7,requireManualDestroy:true});
assert.strictEqual(value.triggerAsyncId(),7);assert.strictEqual(value.asyncId(),id);
assert.strictEqual(hooks.executionAsyncId(),outerId);assert.strictEqual(hooks.triggerAsyncId(),outerTrigger);
const marker={};assert.throws(()=>value.runInAsyncScope(function(){'use strict';result.push('call',this===undefined);throw marker}),error=>error===marker);
assert.strictEqual(hooks.executionAsyncId(),outerId);assert.strictEqual(hooks.triggerAsyncId(),outerTrigger);
assert.strictEqual(hooks.executionAsyncResource(),outerResource);assert.strictEqual(value.emitDestroy(),value);
Promise.resolve().then(()=>result.push('promise'));
setImmediate(()=>{result.push('immediate');hook.disable();console.log(JSON.stringify(result))});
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
fn async_hooks_keep_active_snapshot_during_nested_subscription_changes() {
    const SOURCE: &str = r#"
const assert=require('assert'),{createHook,AsyncResource}=require('async_hooks'),result=[];let first,second;
second=createHook({init(id,type){if(['outer','nested','later'].includes(type))result.push('second',type)}});
first=createHook({init(id,type){if(!['outer','nested','later'].includes(type))return;result.push('first',type);if(type==='outer'){first.disable();second.enable();new AsyncResource('nested')}}});
first.enable();new AsyncResource('outer');new AsyncResource('later');second.disable();
const reads=[],marker={};assert.throws(()=>createHook({get init(){reads.push('init');return 1},get before(){reads.push('before');throw marker}}),error=>error===marker);
const sample=createHook({}),prototype=Object.getPrototypeOf(sample),symbol=Object.getOwnPropertySymbols(sample).find(key=>key.description==='init');let copied=0;
Object.defineProperty(prototype,symbol,{configurable:true,set(value){copied++}});
assert.throws(()=>createHook({promiseResolve(){},trackPromises:false}),{code:'ERR_INVALID_ARG_VALUE'});delete prototype[symbol];
console.log(JSON.stringify([result,reads,copied]));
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
fn native_stat_exact_bigint_metadata_matches_node_across_sync_callback_and_promises() {
    compare_node_stream_source(
        r#"
'use strict';
const fs=require('fs'),path=require('path'),os=require('os'),assert=require('assert');
const dir=fs.mkdtempSync(path.join(os.tmpdir(),'quench-stat-exact-')),file=path.join(dir,'file'),link=path.join(dir,'link');
fs.writeFileSync(file,'abc');fs.symlinkSync(file,link);fs.utimesSync(file,1700000000.999999,1700000001.123456);
const fd=fs.openSync(file,'r'),out=[];
function check(label,big,num,exact){
 for(const key of ['dev','ino','mode','nlink','uid','gid','rdev','size','blksize','blocks']){assert.strictEqual(typeof big[key],'bigint');if(Number.isSafeInteger(num[key]))assert.strictEqual(big[key],BigInt(num[key]));}
 for(const key of ['atime','mtime','ctime','birthtime']){assert.strictEqual(big[key+'Ns']/1000000n,big[key+'Ms']);assert(Math.abs(num[key+'Ms']-Number(big[key+'Ns']/1000000n))<1.001);}
 assert.strictEqual(big.isFile(),num.isFile());assert.strictEqual(big.isSymbolicLink(),num.isSymbolicLink());
 out.push([label,big.isFile(),big.isSymbolicLink(),exact?big.atimeNs.toString():'link',exact?big.mtimeNs.toString():'link']);
}
(async()=>{
 check('statSync',fs.statSync(file,{bigint:true}),fs.statSync(file),true);
 check('lstatSync',fs.lstatSync(link,{bigint:true}),fs.lstatSync(link),false);
 check('fstatSync',fs.fstatSync(fd,{bigint:true}),fs.fstatSync(fd),true);
 for(const [name,arg] of [['stat',file],['lstat',link],['fstat',fd]]){
  const invoke=options=>new Promise((resolve,reject)=>fs[name](arg,options,(error,stats)=>error?reject(error):resolve(stats)));
  check(name,await invoke({bigint:true}),await invoke({}),name!=='lstat');
 }
 check('promiseStat',await fs.promises.stat(file,{bigint:true}),await fs.promises.stat(file),true);
 check('promiseLstat',await fs.promises.lstat(link,{bigint:true}),await fs.promises.lstat(link),false);
 const handle=await fs.promises.open(file,'r');check('handleStat',await handle.stat({bigint:true}),await handle.stat(),true);await handle.close();
 fs.closeSync(fd);fs.rmSync(dir,{recursive:true,force:true});console.log(JSON.stringify(out));
})().catch(error=>{console.error(error);process.exitCode=1;});
"#,
    );
}

#[test]
fn native_timer_callbacks_and_resource_projection_match_node() {
    compare_node_stream_source(
        r#"
'use strict';
const assert=require('assert'),out=[];
for(const value of [null,undefined,0,false,{},'none']){out.push(['clear',String(value),clearTimeout(value),clearInterval(value),clearImmediate(value)]);}
const dormant=setTimeout(()=>assert.fail('dormant timer fired'),10000).unref();
const held=setTimeout(()=>assert.fail('held timer fired'),10000);
const dormantImmediate=setImmediate(()=>{}).unref();
out.push(['resources',process.getActiveResourcesInfo().filter(v=>v==='Timeout').length,process.getActiveResourcesInfo().filter(v=>v==='Immediate').length]);clearTimeout(held);clearTimeout(dormant);clearImmediate(dormantImmediate);
let left=3;const rows=[];
function record(kind,handle,args){assert.strictEqual(this,handle);rows.push([kind,this===handle,args]);if(--left===0){rows.sort((a,b)=>a[0].localeCompare(b[0]));out.push(rows);console.log(JSON.stringify(out));}}
const immediate=setImmediate(function(...args){record.call(this,'immediate',immediate,args)},'i',2);
const timeout=setTimeout(function(...args){const before=process.getActiveResourcesInfo().filter(v=>v==='Timeout').length;clearTimeout(timeout);assert.strictEqual(process.getActiveResourcesInfo().filter(v=>v==='Timeout').length,before-1);record.call(this,'timeout',timeout,args)},1,'t',3);
const interval=setInterval(function(...args){clearInterval(interval);record.call(this,'interval',interval,args)},1,'r',4);
"#,
    );
}

#[test]
fn native_timer_promise_options_validate_with_original_getters_and_coded_errors() {
    compare_node_stream_source(
        r#"
'use strict';
const timers=require('timers/promises'),out=[];
(async()=>{
 for(const [label,call] of [
  ['delay',()=>timers.setTimeout(false)],['options',()=>timers.setTimeout(1,null,2)],
  ['signal',()=>timers.setTimeout(1,null,{signal:null})],['ref',()=>timers.setTimeout(1,null,{ref:2})],
  ['immediate-options',()=>timers.setImmediate(null,2)],['immediate-signal',()=>timers.setImmediate(null,{signal:{}})],['immediate-ref',()=>timers.setImmediate(null,{ref:null})]]){
  try{await call();out.push([label,'accepted'])}catch(e){out.push([label,e.name,e.code,e.message,String(e)]);}
 }
 const log=[],options={get signal(){log.push('signal');return undefined},get ref(){log.push('ref');return true}};
 await timers.setTimeout(1,'done',options);out.push(log);
 const marker={};try{await timers.setImmediate(null,{get signal(){throw marker}})}catch(e){out.push(e===marker)}
 console.log(JSON.stringify(out));
})();
"#,
    );
}

#[test]
fn native_internal_unref_timers_and_promise_init_reference_state_match_node() {
    let source = r#"
"use strict";
const internal=require('internal/timers'),hooks=require('async_hooks'),out=[],phases=[];
out.push(internal===require('internal/timers'),internal.TIMEOUT_MAX,internal.setUnrefTimeout.name,internal.setUnrefTimeout.length,Object.hasOwn(internal.setUnrefTimeout,'prototype'));
const hook=hooks.createHook({init(id,type,trigger,resource){if(type==='Timeout')phases.push([type,resource.hasRef()]);}}).enable();
const t=internal.setUnrefTimeout(function(){out.push(['internal',this===t,arguments.length,this.hasRef()]);},1,'ignored');
require('timers/promises').setTimeout(1,'value',{ref:false}).then(value=>out.push(['promise',value]));
setTimeout(()=>{hook.disable();out.push(phases);console.log(JSON.stringify(out));},30);
"#;
    let observations = ["node", env!("CARGO_BIN_EXE_run-parallel")].map(|executable| {
        let mut command = Command::new(executable);
        command.args(["--expose-internals", "--no-warnings", "-e", source]);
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
fn native_util_string_format_preserves_primitives_builtin_objects_and_original_hooks() {
    compare_node_stream_source(
        r#"
'use strict';
const u=require('util'),out=[],hooks=[];
class Custom{toString(){hooks.push('custom');return 'custom-string'}}
globalThis.Custom=Custom;
const values=[undefined,null,true,false,0,-0,NaN,Infinity,1n,Symbol('x'),'str',{},[],[1,[2]],new Date(0),/abc/,new Number(3),new String('abc'),new Custom(),{[Symbol.toPrimitive](hint){hooks.push(hint);return 'primitive'}},{[Symbol.for('nodejs.util.inspect.custom')](){hooks.push('inspect');return 'inspected'}}];
for(const value of values)try{out.push(u.format('%s',value))}catch(e){out.push([e.name,e.message])}
for(const value of [new Date(0),new Date(NaN),new Number(3),new String('abc'),new Boolean(false),Object(2n),Object(Symbol('boxed'))]){
 value.extra={nested:1};Object.defineProperty(value,'hidden',{value:7});
 out.push(u.format('%s',value));
}
out.push(hooks);console.log(JSON.stringify(out));
"#,
    );
}

#[test]
fn native_internal_microtask_queue_keeps_original_identity_and_job_order() {
    const SOURCE: &str = r#"
const original=queueMicrotask;
Object.defineProperty(globalThis,'queueMicrotask',{value(){throw Error('public queue consulted')},writable:false,configurable:false});
const internal=require('internal/process/task_queues');
console.log(internal.queueMicrotask===original,internal.queueMicrotask.name,internal.queueMicrotask.length);
const trace=[];process.nextTick(()=>trace.push('tick'));
internal.queueMicrotask(()=>{trace.push('microtask');console.log(trace.join(','))});trace.push('sync');
"#;
    compare_node_source_with_args(SOURCE, &["--no-warnings", "--expose-internals"]);
}

#[test]
fn native_promise_inspection_preserves_slots_identity_and_rejection_handling() {
    const SOURCE: &str = r#"
const {internalBinding}=require('internal/test/binding');const u=internalBinding('util');
const value={answer:42},pending=new Promise(()=>{}),fulfilled=Promise.resolve(value),rejected=Promise.reject(value);
for(const p of [pending,fulfilled,rejected])for(const key of ['then','constructor'])Object.defineProperty(p,key,{get(){throw Error(key)}});
console.log(u.getPromiseDetails(pending).length,u.getPromiseDetails(pending)[0],u.getPromiseDetails(fulfilled)[0],u.getPromiseDetails(rejected)[0]);
console.log(u.getPromiseDetails(fulfilled)[1]===value,u.getPromiseDetails(rejected)[1]===value,u.getPromiseDetails({}));
u.markPromiseAsHandled(rejected);u.markPromiseAsHandled(pending);
const events=[];process.on('unhandledRejection',()=>events.push('unhandled'));process.on('rejectionHandled',()=>events.push('handled'));
setImmediate(()=>console.log(JSON.stringify(events)));
"#;
    compare_node_source_with_args(SOURCE, &["--no-warnings", "--expose-internals"]);
}

#[test]
fn canonical_inspection_previews_collection_iterators_without_consuming_or_public_hooks() {
    compare_node_source_with_args(
        r#"
const inspect=require('node:util').inspect,{previewEntries}=require('internal/test/binding').internalBinding('util'),out=[];
const map=new Map([['a',1],['b',2],['c',3]]),set=new Set(['a','b','c']);
for(const value of [map,set,map.keys(),map.values(),map.entries(),set.values(),set.entries()]){
 if(typeof value.next==='function')value.next();
 const first=previewEntries(value),second=previewEntries(value,undefined);out.push([first,second,inspect(value)]);
 if(typeof value.next==='function')out.push(value.next());
}
const iterator=map.entries();iterator.next();map.delete('b');map.set('d',4);out.push(previewEntries(iterator),iterator.next());
map.clear();map.set('z',9);out.push(previewEntries(iterator),iterator.next(),iterator.next(),previewEntries(iterator,true));
const key={k:1},value={v:2},wm=new WeakMap([[key,value]]),ws=new WeakSet([key]);out.push(previewEntries(wm),previewEntries(ws),inspect(wm,{showHidden:true}),inspect(ws,{showHidden:true}));
for(const value of [undefined,null,{},[],[1].values(),new Proxy(map,{})])out.push(previewEntries(value,true)===undefined);
const original=Map.prototype.entries;Map.prototype.entries=()=>{throw Error('public entries')};try{out.push(previewEntries(map),inspect(map))}finally{Map.prototype.entries=original}
console.log(JSON.stringify(out));
"#,
        &["--expose-internals", "--no-warnings"],
    );
}

#[test]
fn async_iterator_protocol_and_secondary_realm_inheritance_match_node() {
    compare_node_stream_source(include_str!(
        "../../node-tests/test-async-iterator-protocol.js"
    ));
}

#[test]
fn generator_loop_return_preserves_cleanup_order_rejections_and_finally() {
    compare_node_stream_source(include_str!(
        "../../node-tests/test-generator-loop-return.js"
    ));
}

#[test]
fn async_delegated_return_unwinds_original_generator_finally() {
    compare_node_stream_source(include_str!(
        "../../node-tests/test-async-delegate-return.js"
    ));
}

#[test]
fn util_call_sites_capture_actual_metadata_without_error_hooks_and_use_node_validation() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-util-real-call-sites.js"),
        &[],
    );
}

#[test]
fn shadow_realms_own_original_node_error_policy_default_hooks_and_private_fallbacks() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-shadow-stack-policy-isolation.js"),
        &[
            "--no-warnings",
            "--expose-internals",
            "--experimental-shadow-realm",
            "--expose-gc",
        ],
    );
}

#[test]
fn getter_operation_columns_remain_distinct_from_call_continuations() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-getter-call-columns.js"),
        &[],
    );
}

#[test]
fn error_source_positions_preserve_captured_compiler_metadata_without_guest_hooks() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-error-source-positions.js"),
        &["--expose-gc", "--expose-internals", "--no-warnings"],
    );
}

#[test]
fn native_caller_location_uses_original_activations_independently_of_error_hooks() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-native-caller-location.js"),
        &["--expose-internals", "--no-warnings"],
    );
}

#[test]
fn utility_sdk_projection_preserves_mime_diff_timing_promise_state_and_uv_protocol_metadata() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-util-sdk-projection.js"),
        &["--expose-internals", "--no-warnings"],
    );
}

#[test]
fn original_sdk_test_harness_runs_hooks_subtests_contexts_and_mock_cleanup() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-sdk-test-harness.js"),
        &["--no-warnings", "--test-reporter=dot"],
    );
}

#[test]
fn promise_async_hooks_observe_real_resources_trigger_identity_and_job_order() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-promise-async-hooks-lifecycle.js"),
        &[],
    );
}

#[test]
fn promise_hooks_keep_suspended_continuations_and_reactions_live_during_gc() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-promise-hooks-gc-roots.js"),
        &["--expose-gc"],
    );
}

#[test]
fn promise_init_hooks_can_settle_await_sources_reentrantly() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-promise-init-reentry.js"),
        &[],
    );
}

#[test]
fn sdk_test_context_survives_native_ticks_timers_and_immediate_callbacks() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-sdk-test-context-callbacks.js"),
        &["--no-warnings", "--test-reporter=dot"],
    );
}

#[test]
fn native_tick_resources_own_mutable_callback_slots_and_complete_actual_hook_lifecycle() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-tick-resource-canonical-slots.js"),
        &[],
    );
}

#[test]
fn awaited_primitives_use_enclosing_async_promise_parent_for_real_hook_resources() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-await-primitive-promise-parent.js"),
        &[],
    );
}

#[test]
fn private_promise_job_snapshots_preserve_public_async_ids_and_isolated_stores() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-async-private-job-identities.js"),
        &["--no-warnings"],
    );
}

#[test]
fn native_secret_key_job_preserves_hook_order_and_async_local_context() {
    compare_node_file_source_with_args(
        include_str!("../../node-tests/test-crypto-native-keygen-hooks-context.js"),
        &["--no-warnings", "--expose-internals"],
    );
}
