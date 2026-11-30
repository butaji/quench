//! Node child-process conformance tests: net servers.

use super::*;

#[test]
fn net_server_reference_requests_preserve_public_hooks_and_real_listener_liveness() {
    const SOURCE: &str = r#"
const net=require('net'),cp=require('child_process'),assert=require('assert'),result=[];
for(const name of ['ref','unref']) {
 const method=net.Server.prototype[name],descriptor=Object.getOwnPropertyDescriptor(net.Server.prototype,name),trace=[];
 result.push([method.name,method.length,Object.hasOwn(method,'prototype'),descriptor.enumerable]);assert.throws(()=>method(),{name:'TypeError'});
 const handle={[name](){trace.push(this===handle)}},receiver={set _unref(value){trace.push(value)},get _handle(){trace.push('get');return handle}};
 assert.strictEqual(method.call(receiver),receiver);assert.deepStrictEqual(trace,[name==='unref','get','get',true]);
 const marker={};assert.throws(()=>method.call({_handle:{[name](){throw marker}}}),error=>error===marker);
}
for(const mode of ['before','after','ref']) {
 const source='const net=require("net");const server=net.createServer();'+(mode==='before'?'server.unref();':'')+'server.listen(0,()=>console.log("listening"));'+(mode==='after'?'server.unref();':'')+(mode==='ref'?'server.unref();server.ref();':'');
 const child=cp.spawnSync(process.execPath,['-e',source],{encoding:'utf8',timeout:1500});assert.strictEqual(child.stdout,'listening\n');
 if(mode==='ref'){assert.strictEqual(child.error.code,'ETIMEDOUT');result.push([mode,child.error.code])}else{assert.strictEqual(child.status,0);assert.strictEqual(child.error,undefined);result.push([mode,child.status])}
}
const server=net.createServer();assert.strictEqual(server._handle,null);assert.strictEqual(server._unref,false);assert.strictEqual(server.unref(),server);assert.strictEqual(server._unref,true);
server.listen(0,()=>{const handle=server._handle;assert.strictEqual(handle.hasRef(),false);assert.strictEqual(server.ref(),server);assert.strictEqual(handle.hasRef(),true);server.close(()=>{assert.strictEqual(server._handle,null);assert.strictEqual(handle.hasRef(),true);setTimeout(()=>{assert.strictEqual(handle.hasRef(),undefined);console.log(JSON.stringify(result))},10)});assert.strictEqual(handle.hasRef(),true);assert.strictEqual(server._handle,null);});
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
fn net_server_constructor_rejects_primitive_options_with_direct_node_errors() {
    const SOURCE: &str = r#"
const net=require('net'),assert=require('assert'),result=[];
for(const value of ['path','',0,1,NaN,true,false,Symbol('options'),1n]) {
 for(const invoke of [value=>net.createServer(value),value=>new net.Server(value),value=>net.Server(value)]) {
  try {invoke(value);assert.fail('expected options rejection')}catch(error){
   assert(error instanceof TypeError);assert.strictEqual(error.code,'ERR_INVALID_ARG_TYPE');
   result.push([error.name,error.code,error.message,String(error),Object.keys(error),Object.hasOwn(Object.getPrototypeOf(error),'constructor')]);
  }
 }
}
for(const value of [undefined,null,{},[],function connection(){}]) {
 const server=net.createServer(value);assert(server instanceof net.Server);assert.strictEqual(server._handle,null);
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
fn native_net_resource_visibility_follows_original_connection_delivery_and_close() {
    compare_node_stream_source(
        r#"
const net=require('net');let peer,client;const count=t=>process.getActiveResourcesInfo().filter(x=>x===t).length;
const server=net.createServer(socket=>{peer=socket;});server.listen(0,'127.0.0.1',()=>{client=net.connect(server.address().port,'127.0.0.1',()=>setImmediate(()=>{
console.log(JSON.stringify([count('TCPSocketWrap'),count('TCPServerWrap')]));client.unref();peer.unref();server.unref();console.log(JSON.stringify([count('TCPSocketWrap'),count('TCPServerWrap')]));client.ref();peer.ref();server.ref();console.log(JSON.stringify([count('TCPSocketWrap'),count('TCPServerWrap')]));client.destroy();peer.end();console.log(count('TCPServerWrap'));server.close(()=>console.log(JSON.stringify([count('TCPSocketWrap'),count('TCPServerWrap')])));
}));});
"#,
    );
}

#[test]
fn native_net_unconsumed_bytes_remain_buffered_and_count_before_data_listeners() {
    compare_node_stream_source(
        r#"
const net=require('net');let client;
const server=net.createServer(socket=>{setTimeout(()=>{
console.log(JSON.stringify([socket.readableLength,socket.bytesRead,socket.readableFlowing==null]));
const data=socket.read();console.log(JSON.stringify(Array.from(data)));socket.end(data);socket.on('close',()=>server.close());
},100);});
server.listen(0,'127.0.0.1',()=>{client=net.connect(server.address().port,'127.0.0.1',()=>client.end(Buffer.from([0,127,128,255])));client.on('data',data=>console.log(JSON.stringify(Array.from(data))));});
"#,
    );
}

#[test]
fn native_net_accepted_resources_are_visible_inside_original_connection_callback() {
    compare_node_stream_source(
        r#"
const net=require('net');let client;
const server=net.createServer(socket=>{console.log(process.getActiveResourcesInfo().filter(x=>x==='TCPSocketWrap').length);socket.end();socket.on('close',()=>server.close());});
server.listen(0,'127.0.0.1',()=>{client=net.connect(server.address().port,'127.0.0.1');client.resume();});
"#,
    );
}

#[test]
fn net_server_uses_original_event_emitter_protocol() {
    compare_node_stream_source(
        r#"
const net=require('net'),{EventEmitter}=require('events');const output=[];
const server=net.createServer();
output.push(['inherit',Object.getPrototypeOf(net.Server)===EventEmitter,Object.getPrototypeOf(net.Server.prototype)===EventEmitter.prototype,server instanceof EventEmitter]);
output.push(['empty',server.emit('unknown'),server.eventNames(),server.getMaxListeners()]);
const original={};try{server.emit('error',original);}catch(error){output.push(['error identity',error===original,error.code]);}
const events=[];server.on('newListener',(type,callback)=>events.push(['add',type,callback.name]));
function callback(){events.push(['callback',this===server]);}
server.once('value',callback);server.prependListener('value',function first(){events.push(['first',this===server]);});
output.push(['raw',server.listeners('value')[1]===callback,server.rawListeners('value')[1].listener===callback]);
output.push(['emit',server.emit('value'),server.emit('value')]);server.removeAllListeners('value');
output.push(['events',events]);
console.log(JSON.stringify(output));
"#,
    );
}

#[test]
fn net_resource_counts_exclude_undelivered_accepted_wrappers() {
    compare_node_stream_source(
        r#"
const net=require('net'),assert=require('assert');const clients=[],accepted=[];let completed=0;
const server=net.createServer(socket=>accepted.push(socket)).listen(0,next);
function next(){const client=net.connect(server.address().port,()=>{if(++completed===8){const count=process.getActiveResourcesInfo().filter(x=>x==='TCPSocketWrap').length;assert.strictEqual(count,clients.length+accepted.length);console.log('resource-count-matches-delivered-wrappers');for(const socket of clients)socket.destroy();for(const socket of accepted)socket.end();server.close();}else next();});clients.push(client);}
"#,
    );
}

#[test]
fn net_create_server_preserves_options_connection_listener_and_arity() {
    compare_node_stream_source(
        r#"
const net=require('net');const output=[];function listener(){}
for(const args of [[],[listener],[{},listener],[null,listener],[undefined,listener]]){const server=net.createServer(...args);output.push([server instanceof net.Server,server.listeners('connection').length,server.listeners('connection')[0]===listener]);}
output.push([net.createServer.name,net.createServer.length]);console.log(JSON.stringify(output));
"#,
    );
}

#[test]
fn net_server_admission_counts_and_drop_addresses_match_node() {
    compare_node_stream_source(
        r#"
'use strict';
const net=require('net'),assert=require('assert');const output=[];
const server=net.createServer(socket=>{
 output.push(['accepted',server._connections,socket.server===server,socket._server===server]);
 socket.on('data',data=>socket.write(data));
});
server.maxConnections=1;
server.on('drop',info=>{
 output.push(['drop',server._connections,Object.getPrototypeOf(info)===null,info.localPort===server.address().port,typeof info.remotePort,info.localFamily,info.remoteFamily]);
});
server.listen(0,()=>{
 const first=net.connect(server.address().port,()=>first.write('one'));
 first.once('data',()=>{
  const second=net.connect(server.address().port);
  second.once('close',()=>{
   output.push(['beforeDestroy',server._connections]);first.destroy();
   server.getConnections((error,count)=>{output.push(['count',error===null,count]);server.close(()=>console.log(JSON.stringify(output)));});
  });
 });
});
"#,
    );
}

#[test]
fn net_server_original_admission_hooks_errors_and_count_timing_match_node() {
    compare_node_stream_source(
        r#"
'use strict';
const net=require('net');const output=[];
const server=net.createServer().listen(0,()=>{
 const original=server._handle.onconnection;
 output.push(['metadata',original.name,original.length,Object.hasOwn(original,'prototype')]);
 server.maxConnections={valueOf(){output.push('limit');return 0;}};
 const handle={
  get getsockname(){output.push('get-local');return function(info){output.push(['local',this===handle,Object.getPrototypeOf(info)===null]);info.address='local';info.port=12;info.family='IPv4';};},
  get getpeername(){output.push('get-peer');return function(info){output.push(['peer',this===handle,Object.getPrototypeOf(info)===null]);info.address='remote';info.port=34;info.family='IPv6';};},
  get close(){output.push('get-close');return function(){output.push(['close',this===handle]);};},
 };
 server.on('drop',info=>output.push(['drop',Object.getPrototypeOf(info)===null,info]));
 original.call(server._handle,0,handle);
 server.once('error',error=>output.push(['error',error.name,error.code,error.errno,error.syscall,error.message]));
 original.call(server._handle,-22,undefined);
 let synchronous=true;
 const returned=server.getConnections((error,count)=>{
  output.push(['count',error===null,count,synchronous]);
  server.close(()=>console.log(JSON.stringify(output)));
 });
 output.push(['return',returned===server,server.getConnections.name,server.getConnections.length]);
 synchronous=false;
});
"#,
    );
}

#[test]
fn net_raw_handle_close_preserves_mutable_callback_and_first_request() {
    compare_node_stream_source(
        r#"
'use strict';
const net=require('net');const output=[];
const server=net.createServer(socket=>socket.on('close',()=>server.close(()=>console.log(JSON.stringify(output))))).listen(0,()=>{
 const client=net.connect(server.address().port,()=>setImmediate(()=>{
  const handle=client._handle;
  handle.close(function(){output.push(['first',this===handle]);});
  const key=Object.getOwnPropertySymbols(handle).find(key=>key.description==='handle_onclose');
  output.push(['symbol',!!key]);
  handle[key]=function(){output.push(['replacement',this===handle]);};
  handle.close(()=>output.push('second'));
 }));
});
"#,
    );
}

#[test]
fn net_default_listener_and_native_endpoint_addresses_match_node() {
    compare_node_stream_source(
        r#"
const net=require('net');const out=[];
const server=net.createServer(socket=>socket.end()).listen(0,()=>{
 const address=server.address();out.push(['server',address.address,address.family]);
 const client=net.connect(address.port,()=>{
  const local={},peer={};const handle=client._handle;
  out.push(['status',handle.getsockname(local),handle.getpeername(peer)]);
  out.push(['endpoints',local.address,local.family,peer.address,peer.family,peer.port===address.port]);
 });
 client.on('close',()=>server.close(()=>console.log(JSON.stringify(out))));
});
"#,
    );
}

#[test]
fn admitted_public_socket_owns_data_and_eof_after_native_read_request() {
    compare_node_file_source_with_args(
        include_str!("../../node-tests/test-native-public-socket-read-owner.js"),
        &["--no-warnings"],
    );
}
