//! Node child-process conformance tests: net sockets.

use super::*;

#[test]
fn net_endpoint_invalid_options_preserve_node_error_codes_and_messages() {
    const SOURCE: &str = r#"
const net=require('net'),assert=require('assert'),result=[];
for(const value of [false,true,{port:false},{port:true},{path:-1},{},{host:'localhost'}]) {
 try {net.createServer().listen(value);assert.fail('expected options rejection')}catch(error){result.push([error.name,error.code,error.message]);}
}
for(const value of [-1,NaN,Infinity,-Infinity,1.5,65536,'65536','']) {
 for(const connect of [false,true])try{if(connect)net.connect({port:value});else net.createServer().listen({port:value});assert.fail('expected port rejection')}catch(error){result.push([error.name,error.code,error.message]);}
}
console.log(JSON.stringify(result));
"#;
    let observations = ["node", env!("CARGO_BIN_EXE_run-parallel")].map(|executable| {
        let mut command = Command::new(executable);
        command.args(["-e", SOURCE]);
        if executable != "node" {
            command.env(quench::shared_run::CHILD_RUNNER_ENV, "1");
        }
        quench_node_test::case_process::observe_command(command, Duration::from_secs(10)).unwrap()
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
fn net_socket_reference_requests_preserve_public_hooks_and_real_socket_liveness() {
    const SOURCE: &str = r#"
const net=require('net'),cp=require('child_process'),assert=require('assert'),result=[];
for(const name of ['ref','unref']) {
 const method=net.Socket.prototype[name],descriptor=Object.getOwnPropertyDescriptor(net.Socket.prototype,name),trace=[];
 result.push([method.name,method.length,Object.hasOwn(method,'prototype'),descriptor.enumerable]);assert.throws(()=>method(),{name:'TypeError'});
 const handle={get [name](){trace.push('method');return function(){trace.push(this===handle)}}},receiver={get _handle(){trace.push('handle');return handle}};
 assert.strictEqual(method.call(receiver),receiver);assert.deepStrictEqual(trace,['handle','handle','method','handle','method',true]);
 const callback=function(){},deferred={_handle:null,[name]:callback,once(event,fn){assert.strictEqual(this,deferred);assert.strictEqual(event,'connect');assert.strictEqual(fn,callback);trace.push('deferred')}};
 assert.strictEqual(method.call(deferred),deferred);assert.strictEqual(trace.pop(),'deferred');
 const marker={};assert.throws(()=>method.call({_handle:{[name](){throw marker}}}),error=>error===marker);
 assert.strictEqual(method.call({_handle:{[name]:1}})._handle[name],1);
}
for(const mode of ['before','after','ref']) {
 const source='const net=require("net");const server=net.createServer(socket=>socket.unref());server.unref();server.listen(0,()=>{const socket=new net.Socket();'+(mode==='before'?'socket.unref();':'')+'socket.connect(server.address().port);socket.once("connect",()=>{console.log("connected");socket.setTimeout(3000,()=>{throw new Error("unexpected socket timeout")});'+(mode!=='before'?'socket.unref();':'')+(mode==='ref'?'socket.ref();':'')+'});});';
 const child=cp.spawnSync(process.execPath,['-e',source],{encoding:'utf8',timeout:1500});assert.strictEqual(child.stdout,'connected\n');
 if(mode==='ref'){assert.strictEqual(child.error.code,'ETIMEDOUT');result.push([mode,child.error.code])}else{assert.strictEqual(child.status,0);assert.strictEqual(child.error,undefined);result.push([mode,child.status])}
}
console.log(JSON.stringify(result));
"#;
    let observations = ["node", env!("CARGO_BIN_EXE_run-parallel")].map(|executable| {
        let mut command = Command::new(executable);
        command.args(["-e", SOURCE]);
        if executable != "node" {
            command.env(quench::shared_run::CHILD_RUNNER_ENV, "1");
        }
        quench_node_test::case_process::observe_command(command, Duration::from_secs(15)).unwrap()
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
fn net_option_validation_preserves_coded_prototypes_original_getters_and_messages() {
    const SOURCE: &str = r#"
const net=require('net'),assert=require('assert'),util=require('util'),result=[],prototypes=new Map(),brands=[];
function capture(action){try{const socket=action();socket.on('error',()=>{});socket.destroy();result.push('ok')}catch(error){
 assert(error instanceof TypeError);assert(util.types.isNativeError(error));const prototype=Object.getPrototypeOf(error);
 const keys=Reflect.ownKeys(prototype).map(String),kind=error.code+keys.join(',');if(prototypes.has(kind))assert.strictEqual(prototypes.get(kind),prototype);else prototypes.set(kind,prototype);
 let owner=prototype,symbol;while(owner&&!symbol){symbol=Object.getOwnPropertySymbols(owner).find(symbol=>symbol.description==='kIsNodeError');owner=Object.getPrototypeOf(owner)}assert.strictEqual(error[symbol],true);brands.push(symbol);result.push(keys);
 result.push([error.name,error.code,error.message,error.toString(),Object.keys(error),prototype.constructor===TypeError]);
}}
for(const value of [undefined,null,false,true,{}, {port:undefined},{path:undefined},{path:null},{path:false},{port:null},{port:0,host:[]},{port:0,host:'a\0b'},{port:0,lookup:1},{port:0,lookup:null}])capture(()=>net.connect(value));
for(const method of [()=>net.connect(),()=>new net.Socket().connect(),()=>new net.Socket().connect({})])capture(method);
for(const key of ['objectMode','readableObjectMode','writableObjectMode'])for(const value of [true,1,'x',{},false])capture(()=>new net.Socket({[key]:value}));
for(const key of ['objectMode','readableObjectMode','writableObjectMode'])capture(()=>net.connect({port:0,[key]:true}));
assert(brands.every(symbol=>symbol===brands[0]));
const trace=[];capture(()=>new net.Socket({get objectMode(){trace.push('object');return false},get readableObjectMode(){trace.push('readable');return 1},get writableObjectMode(){trace.push('writable');return 2}}));result.push(trace);
const marker={};assert.throws(()=>new net.Socket({get objectMode(){throw marker}}),error=>error===marker);
let lookupReads=0;capture(()=>net.connect({port:0,host:'localhost',get lookup(){lookupReads++;return lookupReads===1?function(){}:1}}));result.push(lookupReads);
console.log(JSON.stringify(result));
"#;
    let observations = ["node", env!("CARGO_BIN_EXE_run-parallel")].map(|executable| {
        let mut command = Command::new(executable);
        command.args(["-e", SOURCE]);
        if executable != "node" {
            command.env(quench::shared_run::CHILD_RUNNER_ENV, "1");
        }
        quench_node_test::case_process::observe_command(command, Duration::from_secs(15)).unwrap()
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
fn net_ip_predicates_preserve_original_coercion_exceptions_and_zone_syntax() {
    const SOURCE: &str = r#"
const net=require('net'),assert=require('assert'),result=[];
for(const name of ['isIP','isIPv4','isIPv6']){
 const method=net[name],descriptor=Object.getOwnPropertyDescriptor(method,'name');result.push([method.name,method.length,Object.hasOwn(method,'prototype'),descriptor.writable,descriptor.enumerable,descriptor.configurable]);
 const marker={};assert.throws(()=>net[name]({[Symbol.toPrimitive](){throw marker}}),error=>error===marker);
 assert.throws(()=>net[name](Symbol('ip')),{name:'TypeError'});
 for(const text of ['127.0.0.1','::1','bad','fe80::1%eth_0','fe80::1%eth:0','fe80::1%eth-0','fe80::1%eth.0']){
  let calls=0;const value={[Symbol.toPrimitive](hint){assert.strictEqual(hint,'string');calls++;return text}};
  result.push([name,text,net[name](value),calls]);
 }
}
console.log(JSON.stringify(result));
"#;
    let observations = ["node", env!("CARGO_BIN_EXE_run-parallel")].map(|executable| {
        let mut command = Command::new(executable);
        command.args(["-e", SOURCE]);
        if executable != "node" {
            command.env(quench::shared_run::CHILD_RUNNER_ENV, "1");
        }
        quench_node_test::case_process::observe_command(command, Duration::from_secs(10)).unwrap()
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
fn net_socket_close_completion_follows_ticks_and_releases_captured_handle_reference() {
    const SOURCE: &str = r#"
const net=require('net'),assert=require('assert'),result=[];
(async()=>{
for(const hadError of [false,true])await new Promise((resolve,reject)=>{
 const server=net.createServer(peer=>peer.resume());server.on('error',reject);
 server.listen(0,'127.0.0.1',()=>{
  const socket=net.connect(server.address().port,'127.0.0.1');socket.on('error',()=>{});
  socket.once('connect',()=>{
   const handle=socket._handle,trace=[['open',handle.hasRef()]];let manual=true;
   socket.on('close',error=>{
    if(manual){assert.strictEqual(handle.hasRef(),true);trace.push(['manual',error]);return}
    try{trace.push(['close',handle.hasRef(),error]);assert.strictEqual(handle.hasRef(),false);handle.ref();assert.strictEqual(handle.hasRef(),false);result.push([hadError,trace]);server.close(resolve)}catch(error){reject(error)}
   });
   socket.emit('close',false);manual=false;
   socket.destroy(hadError?new Error('socket failure'):undefined);
   trace.push(['destroy',handle.hasRef(),socket._handle===null]);
   process.nextTick(()=>trace.push(['tick',handle.hasRef()]));
  });
 });
});
for(const hadError of [false,true])await new Promise(resolve=>{
 const socket=new net.Socket(),trace=[];socket.on('error',()=>trace.push('error'));
 socket.on('close',error=>{trace.push(['close',error]);result.push(['nohandle',hadError,trace]);resolve()});
 socket.destroy(hadError?new Error('unconnected failure'):undefined);trace.push('returned');
});
console.log(JSON.stringify(result));
})().catch(error=>{console.error(error);process.exitCode=1});
"#;
    let observations = ["node", env!("CARGO_BIN_EXE_run-parallel")].map(|executable| {
        let mut command = Command::new(executable);
        command.args(["-e", SOURCE]);
        if executable != "node" {
            command.env(quench::shared_run::CHILD_RUNNER_ENV, "1");
        }
        quench_node_test::case_process::observe_command(command, Duration::from_secs(15)).unwrap()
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
fn net_family_attempt_timeout_matches_node_ranges_brands_and_defaults() {
    const SOURCE: &str = r#"
const net=require('net'),assert=require('assert'),result=[];
result.push(['default',net.getDefaultAutoSelectFamilyAttemptTimeout()]);
for(const value of [undefined,null,false,'1',{},Symbol('timeout'),1n,NaN,Infinity,-Infinity,-0,-1,1.5,2147483648,4294967297]) {
  for(const connect of [false,true]) {
    if(connect&&(value===undefined||value===null)) continue;
    try {
      if(connect) net.connect({host:'127.0.0.1',port:1,autoSelectFamilyAttemptTimeout:value});
      else net.setDefaultAutoSelectFamilyAttemptTimeout(value);
      assert.fail('expected rejection');
    } catch(error) {
      assert(error instanceof TypeError || error instanceof RangeError);
      const prototype=Object.getPrototypeOf(error),base=Object.getPrototypeOf(prototype);
      result.push([connect,error.name,error.code,error.message,String(error),Object.keys(error),Object.hasOwn(prototype,'constructor'),Object.hasOwn(base,'constructor')]);
    }
  }
}
for(const value of [1,9,10,500,2147483647]) {
  assert.strictEqual(net.setDefaultAutoSelectFamilyAttemptTimeout(value),undefined);
  result.push([value,net.getDefaultAutoSelectFamilyAttemptTimeout()]);
}
for(const host of ['127.0.0.1','validation.invalid']) {
  const marker={},socket=new net.Socket(),trace=[];
  assert.throws(()=>socket.connect({host,port:1,get autoSelectFamilyAttemptTimeout(){trace.push(socket._handle!==null,socket.connecting);throw marker}}),error=>error===marker);
  result.push(['getter',host,trace]);socket.destroy();
}
console.log(JSON.stringify(result));
"#;
    let observations = ["node", env!("CARGO_BIN_EXE_run-parallel")].map(|executable| {
        let mut command = Command::new(executable);
        command.args(["-e", SOURCE]);
        if executable != "node" {
            command.env(quench::shared_run::CHILD_RUNNER_ENV, "1");
        }
        quench_node_test::case_process::observe_command(command, Duration::from_secs(10)).unwrap()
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
fn net_family_attempt_timeout_cli_preserves_value_and_last_override() {
    const SOURCE: &str = "console.log(require('net').getDefaultAutoSelectFamilyAttemptTimeout())";
    for flags in [
        vec!["--network-family-autoselection-attempt-timeout=1"],
        vec!["--network-family-autoselection-attempt-timeout=123"],
        vec![
            "--network-family-autoselection-attempt-timeout=123",
            "--network-family-autoselection-attempt-timeout=456",
        ],
    ] {
        let observations = ["node", env!("CARGO_BIN_EXE_run-parallel")].map(|executable| {
            let mut command = Command::new(executable);
            command.args(&flags).args(["-e", SOURCE]);
            if executable != "node" {
                command.env(quench::shared_run::CHILD_RUNNER_ENV, "1");
            }
            quench_node_test::case_process::observe_command(command, Duration::from_secs(10))
                .unwrap()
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
}

#[test]
fn net_socket_end_listener_and_write_after_fin_match_node() {
    compare_node_stream_source(
        r#"
const net=require('net'); const out=[];
const reads=[];
const options={get allowHalfOpen(){reads.push('allowHalfOpen');return true;},get noDelay(){reads.push('noDelay');return true;},get extra(){reads.push('extra');return 7;}};
const copied=new net.Socket(options);out.push(['options',reads,copied.allowHalfOpen]);copied.destroy();
for(const half of [false,true]){
 const s=new net.Socket({allowHalfOpen:half}); const original=s.write;
 out.push([half,s.listenerCount('end'),s.listeners('end').map(f=>[f.name,f.length])]);
 const listener=s.listeners('end')[0];
 for(const receiver of [null,undefined]){try{listener.call(receiver);out.push(['receiver','accepted']);}catch(e){out.push(['receiver',e.name]);}}
 s.emit('end'); out.push([half,s.write===original,s.write===original?null:s.write.name,s.write.length]);
 if(!half){
  for(const receiver of [null,undefined]){try{s.write.call(receiver,'x');out.push(['write receiver','accepted']);}catch(e){out.push(['write receiver',e.name]);}}
  const Duplex=require('stream').Duplex,originalBase=Duplex.prototype.write,marker={};
  Duplex.prototype.write=function(chunk,encoding,cb){out.push(['delegate',this===s,chunk,encoding,cb]);return marker;};
  out.push(['delegated return',s.write('x','ascii',null)===marker]);Duplex.prototype.write=originalBase;
 }
 s.destroy();
}
const server=net.createServer(s=>s.end()).listen(0,()=>{
 let callbackError;
 const client=net.connect(server.address().port,()=>client.end());
 client.on('error',e=>{out.push(['error',e.code,e.message,callbackError===e]);});
 client.on('end',()=>{out.push(['end',client.writableEnded]);out.push(['return',client.write('x',e=>{callbackError=e;out.push(['callback',e.code,e.message]);})]);out.push(['sync']);});
 client.on('close',()=>server.close(()=>console.log(JSON.stringify(out))));
});
"#,
    );
}

#[test]
fn net_socket_option_normalization_cache_and_metadata_match_node() {
    compare_node_stream_source(
        r#"
const net=require('net');const out=[];
const socket=new net.Socket({noDelay:false,keepAlive:true,keepAliveInitialDelay:1000});
socket._handle={setNoDelay(...args){out.push(['nodelay',args,this===socket._handle]);return 0;},setKeepAlive(...args){out.push(['keepalive',args,this===socket._handle]);return 0;}};
for(const enable of [undefined,true,true,false,false])out.push(['returnNoDelay',socket.setNoDelay(enable)===socket]);
for(const args of [[true,1000],[true,2000],[true,3000],[false,4000],[false,5000],[true,0],[{enable:true,initialDelay:1234,interval:3456,count:9}]])out.push(['returnKeepAlive',socket.setKeepAlive(...args)===socket]);
out.push(['metadata',net.Socket.prototype.setNoDelay.name,net.Socket.prototype.setNoDelay.length,net.Socket.prototype.setKeepAlive.name,net.Socket.prototype.setKeepAlive.length]);
socket._handle=null;socket.destroy();console.log(JSON.stringify(out));
"#,
    );
}

#[test]
fn original_socket_option_exception_preserves_identity_and_close_progress() {
    compare_node_stream_source(
        r#"
const net=require('net'),assert=require('assert');const marker={};let client;const out=[];
const server=net.createServer(socket=>socket.end()).listen(0,()=>{
 client=net.connect({port:server.address().port,noDelay:true});
 client._handle.setNoDelay=()=>{out.push('option');throw marker;};
 client.on('connect',()=>assert.fail('connect after original option exception'));
});
process.once('uncaughtException',(error,origin)=>{out.push([error===marker,origin]);client.destroy();server.close(()=>console.log(JSON.stringify(out)));});
"#,
    );
}

#[test]
fn native_paused_connected_socket_keeps_reference_bit_without_active_loop_work() {
    compare_node_stream_source(
        r#"
'use strict';
const net=require('net'),assert=require('assert');const output=[];
const server=net.createServer(socket=>socket.unref()).listen(0,()=>{
 const client=net.connect(server.address().port,()=>output.push(['connected',client._handle.hasRef(),client.isPaused()]));client.pause();
 setTimeout(()=>assert.fail('idle referenced socket kept event loop alive'),100).unref();
}).unref();
process.on('exit',()=>console.log(JSON.stringify(output)));
"#,
    );
}

#[test]
fn native_socket_endpoint_getters_follow_original_handle_and_cache_like_node() {
    compare_node_stream_source(
        r#"
'use strict';
const net=require('net'),assert=require('assert');const out=[];
for(const name of ['remoteAddress','remoteFamily','remotePort','localAddress','localFamily','localPort']){
 const d=Object.getOwnPropertyDescriptor(net.Socket.prototype,name);out.push([name,d.enumerable,d.configurable,d.get.name,d.get.length,d.set===undefined,Object.hasOwn(d.get,'prototype')]);
}
const socket=new net.Socket(), calls=[];let fail=true;
const handle={get getpeername(){calls.push('get-peer');return function(o){calls.push(['peer',this===handle,Object.getPrototypeOf(o)===Object.prototype]);o.address='peer';o.family='IPv6';o.port=42;return fail?1:0;};},get getsockname(){calls.push('get-local');return function(o){calls.push(['local',this===handle]);o.address='local';o.family='IPv4';o.port=7;return 1;};}};
socket._handle=handle;socket.connecting=true;out.push(['connecting',socket.remoteAddress]);socket.connecting=false;
out.push(['failed',socket.remoteAddress,!!socket._peername]);fail=false;out.push(['success',socket.remotePort,socket.remoteFamily]);socket._handle=null;out.push(['closed',socket.remoteAddress,socket.localAddress]);
socket._handle=handle;out.push(['local',socket.localAddress,socket.localPort]);socket._handle=null;out.push(['local-after-close',socket.localAddress]);socket._getpeername=()=>({address:'override'});out.push(['override',socket.remoteAddress]);out.push(calls);console.log(JSON.stringify(out));
"#,
    );
}

#[test]
fn socket_end_counts_final_queued_bytes_and_finishes_without_a_transport() {
    compare_node_stream_source(
        r#"
const net=require('net'),events=[];const fresh=new net.Socket();fresh.end(()=>events.push(['fresh',fresh.writable]));
const server=net.createServer(socket=>{let body='';socket.setEncoding('utf8');socket.on('data',chunk=>body+=chunk);socket.on('end',()=>{events.push(['received',body]);socket.end()})});
server.listen(0,'127.0.0.1',()=>{
 const socket=new net.Socket({highWaterMark:0});socket.connect(server.address().port,'127.0.0.1');socket.cork();
 socket.write('hé',()=>events.push(['write',socket.bytesWritten]));socket.end('😀',()=>events.push(['finish',socket.bytesWritten,socket.writable]));events.push(['queued',socket.bytesWritten]);
 socket.on('close',()=>server.close(()=>console.log(JSON.stringify(events))));
});
"#,
    );
}
