//! Node child-process conformance tests: timers.

use super::*;

#[test]
fn console_counters_and_timer_coercion_order_match_node() {
    const SOURCE: &str = r#"
const {Console}=require('console'),result=[],sink={write(){},on(){},removeListener(){}};
const c=new Console(sink,sink);c.log=(...args)=>result.push(['log',...args]);process.emitWarning=message=>result.push(['warning',message]);
c.count('x');c.count('x');c.countReset('x');c.countReset('x');c.count('x');c.count({toString(){return 'object'}});c.countReset({toString(){return 'object'}});
try{c.count(Symbol('x'))}catch(e){result.push(['error',e.name])}
process.hrtime=previous=>previous===undefined?[1,0]:[0,123000];
c.time('a');c.time('a');c.timeLog('a','extra');c.timeEnd('a');c.timeLog('a');c.timeEnd('a');
const trace=[],label={toString(){trace.push('label');return 'b'}};c.time(label);c.timeEnd(label);result.push(trace);
console.log(JSON.stringify(result));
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
    }
    assert_eq!(observations[0].stdout, observations[1].stdout);
}

#[test]
fn native_timer_disposal_metadata_and_destroyed_phases_match_node() {
    compare_node_stream_source(
        r#"
'use strict';
const assert=require('assert'),out=[],rows=[];
for(const [kind,handle] of [['Timeout',setTimeout(()=>assert.fail('disposed timeout fired'),10000)],['Interval',setInterval(()=>assert.fail('disposed interval fired'),10000)],['Immediate',setImmediate(()=>assert.fail('disposed immediate fired'))]]){
 const proto=Object.getPrototypeOf(handle);
 for(const key of ['close',Symbol.dispose]){const d=Object.getOwnPropertyDescriptor(proto,key);out.push([kind,String(key),d?[d.value.name,d.value.length,d.writable,d.enumerable,d.configurable]:null]);}
 out.push([kind,'live',handle._destroyed,handle.hasRef()]);
 out.push([kind,'dispose',handle[Symbol.dispose](),handle._destroyed,handle.hasRef()]);
 if(kind!=='Immediate')out.push([kind,'close',handle.close()===handle,handle._destroyed,handle.hasRef()]);
 handle[Symbol.dispose]();
}
const timeout=setTimeout(function(){rows.push(['timeout','during',this===timeout,this._destroyed,this.hasRef()]);process.nextTick(()=>rows.push(['timeout','after',timeout._destroyed,timeout.hasRef()]));},1);
const interval=setInterval(function(){rows.push(['interval','during',this===interval,this._destroyed,this.hasRef()]);assert.strictEqual(this.close(),this);rows.push(['interval','after',this._destroyed,this.hasRef()]);},1);
const immediate=setImmediate(function(){rows.push(['immediate','during',this===immediate,this._destroyed,this.hasRef()]);});
process.on('exit',()=>{rows.sort((a,b)=>JSON.stringify(a).localeCompare(JSON.stringify(b)));out.push(rows);console.log(JSON.stringify(out));});
"#,
    );
}

#[test]
fn native_immediate_destroyed_setter_failure_preserves_original_callback_ownership() {
    compare_node_stream_source(
        r#"
'use strict';
const out=[],marker={};
const immediate=setImmediate(()=>out.push('fired'));
Object.defineProperty(immediate,'_destroyed',{configurable:true,get(){return false},set(value){out.push(['set',value]);throw marker;}});
try{clearImmediate(immediate)}catch(error){out.push(error===marker);}
Object.defineProperty(immediate,'_destroyed',{value:false,writable:true,enumerable:true,configurable:true});
setImmediate(()=>{out.push('rescue');console.log(JSON.stringify(out));process.exit(0);});
"#,
    );
}

#[test]
fn native_timer_custom_promisify_getters_preserve_exports_identity_and_mutation() {
    compare_node_stream_source(
        r#"
'use strict';
const assert=require('assert'),timers=require('timers'),promises=require('timers/promises'),util=require('util'),out=[];
for(const name of ['setTimeout','setImmediate']){
 assert.strictEqual(timers[name],globalThis[name]);const d=Object.getOwnPropertyDescriptor(timers[name],util.promisify.custom);
 out.push([name,d.enumerable,d.configurable,d.get.name,d.get.length,d.set===undefined,Object.hasOwn(d.get,'prototype'),util.promisify(timers[name])===promises[name],d.get.call(null)===promises[name]]);
 const original=promises[name],marker=function changed(){};promises[name]=marker;out.push(util.promisify(timers[name])===marker);promises[name]=original;
}
Promise.all([util.promisify(timers.setTimeout)(1,'timeout'),util.promisify(timers.setImmediate)('immediate')]).then(values=>{out.push(values);console.log(JSON.stringify(out));});
"#,
    );
}

#[test]
fn native_timer_primitive_aliases_cancel_original_handles_like_node() {
    compare_node_stream_source(
        r#"
"use strict";
const assert=require('assert'),out=[],fired=[];
const a=setTimeout(()=>fired.push('number'),10),b=setInterval(()=>fired.push('string'),10);
const proto=Object.getPrototypeOf(a),method=proto[Symbol.toPrimitive],d=Object.getOwnPropertyDescriptor(proto,Symbol.toPrimitive);
out.push([method.name,method.length,d.writable,d.enumerable,d.configurable,Object.hasOwn(method,'prototype')]);
const primitive=Object.getOwnPropertySymbols(a).find(s=>s.description==='kHasPrimitive');
const asyncId=Object.getOwnPropertySymbols(a).find(s=>s.description==='asyncId');
out.push(a[primitive],typeof a[asyncId]);
const id=+a;out.push(typeof id,Number.isNaN(id),id===method.call(a),String(a)===String(id),a[primitive]);
clearTimeout(id);clearInterval(String(b));out.push(a._destroyed,b._destroyed);
const c=setTimeout(()=>fired.push('uncoerced'),1);clearTimeout(c[asyncId]);
const e=setTimeout(()=>fired.push('getter'),10),original=e[asyncId],log=[];
Object.defineProperty(e,asyncId,{configurable:true,get(){log.push('id');return original;}});
Object.defineProperty(e,primitive,{configurable:true,get(){log.push('flag');return false;},set(v){log.push(['set',v]);}});
out.push(method.call(e)===original,log.slice());clearTimeout(original);
const marker={},f=setTimeout(()=>fired.push('throw'),10);
Object.defineProperty(f,primitive,{configurable:true,get(){throw marker;}});
try{method.call(f)}catch(error){out.push(error===marker)}
Object.defineProperty(f,primitive,{configurable:true,value:false,writable:true});clearTimeout(f);
setTimeout(()=>{out.push(fired);console.log(JSON.stringify(out));},30);
"#,
    );
}

#[test]
fn native_timer_refresh_reactivates_original_slots_and_repeat_transitions_like_node() {
    compare_node_stream_source(
        r#"
"use strict";
const assert=require('assert'),out=[],fired=[];
const cleared=setTimeout(()=>fired.push('cleared'),1);clearTimeout(cleared);out.push(cleared.refresh()===cleared,cleared._idleTimeout,cleared._onTimeout);
const replaced=setTimeout(()=>assert.fail('old callback invoked'),1,'old');replaced._timerArgs=['new'];replaced._onTimeout=function(arg){out.push(this===replaced,arg);};
let count=0,oldId;
const timer=setTimeout(function(arg){
 count++;out.push(['phase',count,this===timer,arg,timer._destroyed]);
 if(count===1){out.push(timer.refresh()===timer);}
 if(count===2){process.nextTick(()=>{out.push(['completed',timer._destroyed,typeof timer._onTimeout]);const key=Object.getOwnPropertySymbols(timer).find(s=>s.description==='asyncId');oldId=timer[key];let assigned;const marker={};Object.defineProperty(timer,key,{configurable:true,get(){throw marker;},set(value){assigned=value;}});out.push(timer.refresh()===timer,assigned!==oldId,timer._destroyed);Object.defineProperty(timer,key,{configurable:true,writable:true,enumerable:true,value:assigned});});}
 if(count===3){clearTimeout(timer);out.push(['cancel',timer._destroyed,timer._idleTimeout,timer._onTimeout]);}
},1,'value');
const unref=setTimeout(()=>fired.push('unref'),1);unref.unref();out.push(unref.refresh()===unref,unref.hasRef());
let switched=0;const switchTimer=setTimeout(()=>{switched++;if(switched===1){switchTimer._repeat=1;}else{clearInterval(switchTimer);}},1);
const d=Object.getOwnPropertyDescriptor(Object.getPrototypeOf(timer),'refresh');out.push([d.value.name,d.value.length,d.writable,d.enumerable,d.configurable,Object.hasOwn(d.value,'prototype')]);
setTimeout(()=>{out.push(['end',count,switched,fired,timer._destroyed,typeof timer._onTimeout]);console.log(JSON.stringify(out));},30);
"#,
    );
}

#[test]
fn native_internal_timer_require_and_resolution_obey_exposure_flag() {
    let source = r#"for(const operation of [()=>require('internal/timers').setUnrefTimeout,()=>require.resolve('internal/timers')]){try{const value=operation();console.log(JSON.stringify([typeof value,typeof value==='string'?value:value.name]));}catch(error){console.log(JSON.stringify([error.name,error.code,error.message.split('\n')[0]]));}}
"#;
    for expose in [false, true] {
        let observations = ["node", env!("CARGO_BIN_EXE_run-parallel")].map(|executable| {
            let mut command = Command::new(executable);
            if expose {
                command.arg("--expose-internals");
            }
            command.args(["-e", source]);
            if executable != "node" {
                command.env(quench::shared_run::CHILD_RUNNER_ENV, "1");
            }
            quench_node_test::case_process::observe_command(command, Duration::from_secs(5))
                .unwrap()
        });
        for observation in &observations {
            assert!(!observation.timed_out);
            assert_eq!(observation.exit_code, Some(0));
            assert!(observation.stderr.is_empty());
        }
        assert_eq!(observations[0].stdout, observations[1].stdout);
    }
}

#[test]
fn native_internal_timer_clock_preserves_metadata_and_monotonic_origin() {
    let source = r#"
"use strict";
const {internalBinding}=require('internal/test/binding'),binding=internalBinding('timers'),fn=binding.getLibuvNow,out=[];
const d=Object.getOwnPropertyDescriptor(binding,'getLibuvNow');out.push(binding===internalBinding('timers'),fn.name,fn.length,Object.hasOwn(fn,'prototype'),d.writable,d.enumerable,d.configurable);
for(const receiver of [undefined,{},binding]){try{const value=fn.call(receiver);out.push(['value',Number.isInteger(value),value>=0,value<0x3ffffff]);}catch(error){out.push([error.name,error.code||null,error.message]);}}
process.uptime=()=>99999999;const begin=binding.getLibuvNow();while(binding.getLibuvNow()-begin<2){}out.push(binding.getLibuvNow()-begin>=2);console.log(JSON.stringify(out));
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
