//! Node child-process conformance tests: child ipc.

use super::*;

#[test]
#[cfg(unix)]
fn child_ipc_stdio_maps_a_real_duplex_socket_at_standard_and_extra_descriptors() {
    let source = r#"const {spawn}=require('child_process');let index=0;const results=[];
const slots=[0,3,5];function next(){if(index===slots.length){console.log(JSON.stringify(results));return;}
const slot=slots[index++];const stdio=['ignore','pipe','ignore'];while(stdio.length<=slot)stdio.push(null);stdio[slot]='ipc';
const child=spawn(process.argv[1],['-e',`console.log(JSON.stringify([process.channel.fd,require('fs').fstatSync(process.channel.fd).isSocket(),process.env.NODE_CHANNEL_FD===undefined]));`],{stdio});
let output='';child.stdout.on('data',chunk=>output+=chunk);child.on('error',error=>{throw error});child.on('close',(code,signal)=>{results.push([child.stdio.map(stream=>stream===null),code,signal,output]);next()});}next();"#;
    let node = Command::new("node")
        .arg("-p")
        .arg("process.execPath")
        .output()
        .unwrap();
    assert!(node.status.success());
    let node = String::from_utf8(node.stdout).unwrap();
    let observations = ["node", env!("CARGO_BIN_EXE_run-parallel")].map(|executable| {
        let mut command = Command::new(executable);
        command.args(["-e", source, node.trim()]);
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
#[cfg(unix)]
fn fork_json_ipc_matches_node_frames_callbacks_and_disconnect_lifecycle() {
    let directory = tempfile::tempdir().unwrap();
    let child = directory.path().join("ipc-child.cjs");
    std::fs::write(&child, r#"const stringify=JSON.stringify;JSON.parse=()=>{throw Error('guest parse')};JSON.stringify=()=>{throw Error('guest stringify')};
process.on('message',message=>{process.send({text:message.text,length:message.big.length,tail:message.big.slice(-2)});process.disconnect();});"#).unwrap();
    let source = r#"const {fork}=require('child_process');const stringify=JSON.stringify;const events=[];
const options={silent:true};const child=fork(process.argv[1],[],options);
events.push(['initial',child.connected,child.stdio.map(stream=>stream===null),Object.hasOwn(options,'stdio')]);
const control=child.channel,prototype=Object.getPrototypeOf(control),fdDescriptor=Object.getOwnPropertyDescriptor(prototype,'fd');
events.push(['shape',child.send.name,child.send.length,!!child.send.prototype,child.disconnect.name,child.disconnect.length,!!child.disconnect.prototype,
prototype.constructor.name,prototype.constructor.length,control instanceof require('events').EventEmitter,
control.ref.name,control.ref.length,!!control.ref.prototype,fdDescriptor.get.name,fdDescriptor.get.length,fdDescriptor.enumerable,fdDescriptor.configurable]);
child.stderr.on('data',chunk=>process.stderr.write(chunk));
for(const message of [undefined,Symbol('x'),()=>{}]){try{child.send(message)}catch(error){events.push(['error',error.name,error.code,error.message])}}
const circular={};circular.self=circular;try{child.send(circular)}catch(error){events.push(['circular',error.name])}
JSON.parse=()=>{throw Error('guest parse')};JSON.stringify=()=>{throw Error('guest stringify')};
child.on('message',message=>events.push(['message',message]));child.on('disconnect',()=>events.push(['disconnect',child.connected,child.channel===null,control.fd]));
child.on('close',(code,signal)=>{events.push(['close',code,signal]);child.send('closed',error=>{events.push(['closed-send',error.name,error.code,error.message]);console.log(stringify(events))})});
child.send({toJSON(){events.push(['toJSON']);return {text:'hé😀\n',big:'x'.repeat(180000)+'尾😀'}}},error=>events.push(['sent',error]));
process.nextTick(()=>events.push(['tick']));"#;
    let observations = ["node", env!("CARGO_BIN_EXE_run-parallel")].map(|executable| {
        let mut command = Command::new(executable);
        command.args(["-e", source, child.to_str().unwrap()]);
        if executable != "node" {
            command.env(quench::shared_run::CHILD_RUNNER_ENV, "1");
        }
        quench_node_test::case_process::observe_command(command, Duration::from_secs(10)).unwrap()
    });
    for observation in &observations {
        assert!(
            !observation.timed_out,
            "{}",
            String::from_utf8_lossy(&observation.stdout)
        );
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
fn ipc_counted_references_preserve_initial_state_explicit_overrides_and_exit() {
    for (methods, kept) in [
        ("['unrefCounted']", true),
        ("['refCounted','unrefCounted']", false),
        ("['refCounted','refCounted','unrefCounted']", true),
        ("['unref','refCounted','refCounted']", false),
        ("['ref','unrefCounted']", true),
        (
            "['unrefCounted','refCounted','refCounted','unrefCounted']",
            false,
        ),
    ] {
        let source = format!(
            r#"
const assert=require('assert'),{{spawn}}=require('child_process');
const child=spawn(process.execPath,['-e','process.on("message",()=>process.exit(0))'],{{stdio:['ignore','ignore','ignore','ipc']}});
child.unref();
for(const name of ['refCounted','unrefCounted']){{
 const method=child.channel[name],descriptor=Object.getOwnPropertyDescriptor(Object.getPrototypeOf(child.channel),name);
 assert.strictEqual(method.name,name);assert.strictEqual(method.length,0);
 assert.strictEqual(descriptor.enumerable,false);assert.strictEqual(descriptor.writable,true);assert.strictEqual(descriptor.configurable,true);
 assert.throws(()=>method.call({{}}),TypeError);assert.throws(()=>Reflect.construct(method,[]),TypeError);
}}
for(const method of {methods})assert.strictEqual(child.channel[method](),undefined);
console.log('setup');setTimeout(()=>{{console.log('kept');child.send('done')}},50).unref();
"#
        );
        let observations = compare_node_stream_source(&source);
        assert_eq!(
            String::from_utf8_lossy(&observations[1].stdout),
            if kept { "setup\nkept\n" } else { "setup\n" }
        );
    }
}

#[test]
fn ipc_process_counted_references_compose_with_implicit_listener_counts() {
    let observations = compare_node_stream_source(
        r#"
const assert=require('assert'),{spawn}=require('child_process');
(async()=>{
 const out=[];
 for(const keep of [false,true]){
  const source=`process.on('message',()=>{});process.on('disconnect',()=>{});
  process.channel.unrefCounted();process.channel.unrefCounted();
  if(${keep})process.channel.refCounted();
  console.log('setup');setTimeout(()=>{console.log('kept');process.exit(0)},50).unref();`;
  const child=spawn(process.execPath,['-e',source],{stdio:['ignore','pipe','pipe','ipc']});
  let stdout='',stderr='';child.stdout.on('data',chunk=>stdout+=chunk);child.stderr.on('data',chunk=>stderr+=chunk);
  const code=await new Promise((resolve,reject)=>{child.on('error',reject);child.on('close',resolve)});
  assert.strictEqual(code,0);assert.strictEqual(stderr,'');assert.strictEqual(stdout,keep?'setup\nkept\n':'setup\n');out.push(stdout);
 }
 console.log(JSON.stringify({complete:true,out}));
})().catch(error=>{console.error(error);process.exitCode=1});
"#,
    );
    let result: serde_json::Value = serde_json::from_slice(&observations[1].stdout).unwrap();
    assert_eq!(result["complete"], true);
}

#[test]
fn advanced_ipc_serialization_carries_v8_values_like_node() {
    compare_node_stream_source(
        r#"
const {spawn}=require('child_process');
const child=`process.on('message',m=>{process.send({map:m.map instanceof Map&&m.map.get(1),self:m.self===m,big:m.big+1n,date:m.date instanceof Date,bytes:[...m.bytes]});process.disconnect()})`;
const c=spawn(process.execPath,['-e',child],{stdio:['inherit','inherit','inherit','ipc'],serialization:'advanced'});
const message={map:new Map([[1,'one']]),big:41n,date:new Date(0),bytes:new Uint8Array([1,2,3])};message.self=message;
c.on('message',reply=>console.log(JSON.stringify(reply,(k,v)=>typeof v==='bigint'?`${v}n`:v)));
c.on('exit',code=>console.log('exit',code));
c.send(message);
"#,
    );
}
