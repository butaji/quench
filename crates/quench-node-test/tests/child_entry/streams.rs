//! Node child-process conformance tests: streams.

use super::*;

#[test]
fn stream_defaults_match_node_mutation_descriptors_and_validation() {
    let source = r#"
const s = require('stream');
function snapshot() {
  console.log(JSON.stringify([s.getDefaultHighWaterMark(), s.getDefaultHighWaterMark(true),
    new s.Readable({read(){}}).readableHighWaterMark,
    new s.Writable({write(c,e,cb){cb()}}).writableHighWaterMark]));
}
snapshot();
for (const [mode,value] of [[false,1024],[true,7],[false,0]]) {
  s.setDefaultHighWaterMark(mode,value); snapshot();
}
for (const value of [undefined,null,'2',1.5,-1,Infinity,NaN]) {
  try { s.setDefaultHighWaterMark(false,value); console.log('accepted'); }
  catch (e) { console.log(JSON.stringify([e.name,e.code,e.message])); }
}
for (const name of ['getDefaultHighWaterMark','setDefaultHighWaterMark']) {
  const f=s[name],d=Object.getOwnPropertyDescriptor(s,name);
  console.log(JSON.stringify([f.name,f.length,!!f.prototype,d.writable,d.enumerable,d.configurable]));
}
"#;
    compare_node_stream_source(source);
}

#[test]
fn console_write_error_policy_preserves_identity_and_guards_stream_errors() {
    const SOURCE: &str = r#"
const {Console}=require('console'),EE=require('events');const result=[];
const marker={},overflow=new RangeError('Maximum call stack size exceeded');
for(const ignoreErrors of [undefined,true,false,0,null]){
 const stream=new EE();let writes=[];
 stream.write=function(text,callback){writes.push([text,typeof callback,this.listenerCount('error')]);throw marker};
 const console=new Console({stdout:stream,stderr:stream,ignoreErrors});
 let thrown=false;try{console.log('value')}catch(error){thrown=error===marker}
 result.push([console._ignoreErrors,writes,thrown,stream.listenerCount('error'),Object.getOwnPropertyDescriptor(console,'_ignoreErrors').enumerable]);
}
const stream=new EE();stream.write=()=>{throw overflow};const logger=new Console({stdout:stream});
try{logger.warn('overflow')}catch(error){result.push(['overflow',error===overflow,stream.listenerCount('error')])}
const asyncStream=new EE();asyncStream._writableState={errorEmitted:false};
asyncStream.write=function(text,callback){result.push(['write',text,this.listenerCount('error')]);process.nextTick(()=>{callback(marker);result.push(['before-error',this.listenerCount('error')]);this.emit('error',marker);this._writableState.errorEmitted=true;result.push(['after-error',this.listenerCount('error')])});return true};
new Console({stdout:asyncStream}).log('async');result.push(['after-log',asyncStream.listenerCount('error')]);
setImmediate(()=>{console.log(JSON.stringify(result))});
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
fn stream_emit_close_option_suppresses_only_close_and_preserves_destroy_errors() {
    const SOURCE: &str = r#"
const stream=require('stream'),assert=require('assert'),result=[];
(async()=>{
for(const name of ['Readable','Writable','Duplex'])for(const emitClose of [true,false])await new Promise((resolve,reject)=>{
 const marker=new Error('destroy marker'),trace=[],value=new stream[name]({emitClose,read(){},write(chunk,encoding,callback){callback()}});
 value.on('error',error=>{assert.strictEqual(error,marker);trace.push('error')});value.on('close',()=>trace.push('close'));
 value.destroy(marker);trace.push('returned');setImmediate(()=>setImmediate(()=>{try{assert.deepStrictEqual(trace,emitClose?['returned','error','close']:['returned','error']);result.push([name,emitClose,trace,value.closed,value._readableState?.closeEmitted,value._writableState?.closeEmitted]);resolve()}catch(error){reject(error)}}));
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
fn native_socket_paused_accept_defers_actual_reads_until_resume() {
    compare_node_stream_source(
        r#"
'use strict';
const net=require('net'),assert=require('assert');const out=[];
const server=net.createServer({pauseOnConnect:true},socket=>{
 socket.on('data',data=>{out.push(['data',data.toString()]);socket.end();});
 setTimeout(()=>{
  out.push(['paused',socket.bytesRead,socket.readableFlowing,socket.isPaused()]);assert.strictEqual(socket.bytesRead,0);socket.resume();
 },20);
}).listen(0,()=>{
 const client=net.connect(server.address().port,()=>client.write('payload'));
 client.on('close',()=>server.close(()=>console.log(JSON.stringify(out))));
});
"#,
    );
}

#[test]
fn stream_resume_preserves_readable_listener_buffer_ownership() {
    compare_node_stream_source(
        r#"
'use strict';
const {Readable}=require('node:stream');
const out=[];
const stream=new Readable({read(){}});
stream.on('readable',()=>{});
stream.on('data',chunk=>out.push(['data',chunk.toString()]));
stream.resume();
stream.push('retained');
process.nextTick(()=>{
 out.push(['state',stream.readableFlowing,stream.isPaused(),stream.readableLength]);
 out.push(['read',stream.read()?.toString()]);
 console.log(JSON.stringify(out));
});
"#,
    );
}

#[test]
fn stream_explicit_flowing_false_prevents_automatic_data_resume() {
    compare_node_stream_source(
        r#"
'use strict';
const {Readable}=require('stream');const out=[];let reads=0;
const stream=new Readable({read(){reads++;this.push('x');this.push(null);}});
stream.readableFlowing=false;stream.on('data',data=>out.push(['data',data.toString()]));
out.push(['initial',stream.isPaused(),stream.readableFlowing,reads]);
process.nextTick(()=>{out.push(['tick',stream.isPaused(),stream.readableFlowing,reads]);stream.resume();});
stream.on('end',()=>{out.push(['end',reads]);console.log(JSON.stringify(out));});
"#,
    );
}

#[test]
fn native_stream_duplex_pair_preserves_metadata_demand_finish_and_peer_destruction() {
    compare_node_stream_source(
        r#"
const {duplexPair,Duplex}=require('stream'),out=[],events=[];const f=duplexPair;out.push(['function',f.name,f.length,Object.hasOwn(f,'prototype'),Object.getOwnPropertyDescriptor(require('stream'),'duplexPair')]);
const [a,b]=f({objectMode:true,highWaterMark:2});const proto=Object.getPrototypeOf(a);out.push(['side',a instanceof Duplex,b instanceof Duplex,a!==b,Object.getPrototypeOf(b)===proto,proto.constructor.name,Object.getOwnPropertyNames(proto),Object.getOwnPropertySymbols(proto).map(s=>[String(s),Object.getOwnPropertyDescriptor(proto,s).value.name]),Object.getOwnPropertySymbols(a).map(s=>[String(s),typeof a[s]])]);
const item={id:1};a.write(item,()=>events.push('write-callback'));events.push(['queued',a.writableLength,b.readableLength]);const value=b.read();events.push(['read',value===item]);a.end(()=>events.push('finish-callback'));b.on('end',()=>events.push('peer-end'));b.resume();a.on('finish',()=>events.push('finish'));setImmediate(()=>{out.push(['flow',events]);const [c,d]=f();const error=new Error('marker'),closed=[];c.on('error',e=>closed.push(['error',e===error]));d.on('error',()=>closed.push('peer-error'));c.on('close',()=>closed.push('close'));d.on('close',()=>closed.push('peer-close'));c.destroy(error);setImmediate(()=>{out.push(['destroy',closed,c.destroyed,d.destroyed]);console.log(JSON.stringify(out));});});

"#,
    );
}

#[test]
fn native_stream_emitters_preserve_capture_flags_limits_and_domain_owner() {
    compare_node_stream_source(
        r#"
const {Readable,Writable,Duplex,PassThrough}=require('stream'),EE=require('events'),out=[];
for(const Type of [Readable,Writable,Duplex,PassThrough]){const s=new Type({read(){},write(c,e,cb){cb()},captureRejections:true});const symbols=Object.getOwnPropertySymbols(s),shape=symbols.find(x=>String(x)==='Symbol(shapeMode)'),capture=symbols.find(x=>String(x)==='Symbol(kCapture)');s.setMaxListeners(7);out.push([Type.name,s[shape],s[capture],s._maxListeners,s.getMaxListeners(),Object.getOwnPropertyDescriptor(s,capture)]);s.destroy();}
const domain=require('domain').create(),marker=new Error('marker');let stream;domain.on('error',e=>out.push(['domain-error',e===marker,e.domainEmitter===stream,e.domain===domain]));domain.run(()=>{stream=new PassThrough({autoDestroy:false});out.push(['domain',stream.domain===domain,domain.members.includes(stream),domain.members.length]);});try{stream.emit('error',marker)}catch(e){out.push(['thrown',e===marker])}setImmediate(()=>console.log(JSON.stringify(out)));

"#,
    );
}

#[test]
fn canonical_web_streams_share_globals_and_preserve_byte_and_abort_algorithms() {
    compare_node_stream_source(
        r#"
const web=require('stream/web');
console.log(['ReadableStream','WritableStream','TransformStream','TextEncoderStream','TextDecoderStream'].every(name=>web[name]===globalThis[name]));
(async()=>{
 const bytes=new web.ReadableStream({type:'bytes',start(c){c.enqueue(new Uint8Array([1,2,3]));c.close()}});
 const reader=bytes.getReader({mode:'byob'});const buffer=new Uint8Array(8);const first=await reader.read(buffer);
 console.log(first.done,JSON.stringify([...first.value]),buffer.byteLength);
 const final=await reader.read(new Uint8Array(2));console.log(final.done,final.value.byteLength);
 const reason={reason:42};await new web.ReadableStream({cancel(value){console.log('cancel',value===reason)}}).cancel(reason);
 const writable=new web.WritableStream({abort(value){console.log('abort',value===reason)}});await writable.abort(reason);
 const encoder=new web.TextEncoderStream(),r=encoder.readable.getReader(),w=encoder.writable.getWriter();
 const read=r.read();await w.write('\ud83d');await w.write('\ude00');console.log('encoded',JSON.stringify([...(await read).value]));
 await w.close();console.log('closed',(await r.read()).done);
})().catch(error=>{console.error(error);process.exitCode=1});
"#,
    );
}

#[test]
fn stream_callable_duplex_transform_and_passthrough_initialize_supplied_receivers() {
    let observations = compare_node_stream_source(
        r#"
const stream=require('node:stream');
(async()=>{
const out=[];
for(const name of ['Duplex','Transform','PassThrough']){
 const C=stream[name];const parent=stream[name==='Duplex'?'Readable':name==='Transform'?'Duplex':'Transform'];
 function Derived() {this.returned=C.call(this,{read(){},write(c,e,cb){cb()},transform(c,e,cb){cb(null,c)}})}
 Object.setPrototypeOf(Derived.prototype,C.prototype);
 const d=new Derived();out.push([name,d instanceof C,!!d._readableState,!!d._writableState,d.returned===undefined,d.allowHalfOpen]);
 const plain=C({read(){},write(c,e,cb){cb()}});out.push(['factory',name,plain instanceof C]);
 class Child extends C {constructor(){super({read(){},write(c,e,cb){cb()}});this.marker=42}}
 const child=new Child();out.push(['subclass',name,child instanceof Child,child instanceof C,child.marker]);
 const target=Object.create(C.prototype);out.push(['call',name,C.call(target,{read(){},write(c,e,cb){cb()}})===undefined,!!target._readableState,!!target._writableState]);
 const closed=new C({readable:false,writable:false,allowHalfOpen:false});out.push(['disabled',name,closed.readableEnded,closed.writableFinished,closed.allowHalfOpen]);
 out.push(['metadata',name,C.name,C.length,Object.getPrototypeOf(C)===parent,C.prototype.constructor===C,Object.getOwnPropertyDescriptor(C,'prototype').writable]);
}
async function collect(value,input){const values=[];value.on('data',c=>values.push(c.toString()));const done=new Promise((resolve,reject)=>{value.on('error',reject);value.on('end',resolve)});value.end(input);await done;return values.join('')}
let transformed;let constructions=0;
function Upper(){stream.Transform.call(this,{construct(cb){constructions++;cb()},transform(c,e,cb){out.push(['transform receiver',this===transformed]);cb(null,c.toString().toUpperCase())},flush(cb){out.push(['flush receiver',this===transformed]);cb(null,'!')}})}
Object.setPrototypeOf(Upper.prototype,stream.Transform.prototype);transformed=new Upper();
out.push(['output',await collect(transformed,'hello'),constructions]);
function Through(){stream.PassThrough.call(this)}Object.setPrototypeOf(Through.prototype,stream.PassThrough.prototype);
out.push(['passthrough',await collect(new Through(),'data')]);
out.push(['custom pass',await collect(new stream.PassThrough({transform(c,e,cb){cb(null,'custom')}}),'data')]);
const chunk=Buffer.from('direct');let direct;
stream.PassThrough.prototype._transform.call({push(){throw Error('unexpected push')}},chunk,'buffer',(error,value)=>{direct=[error===null,value===chunk]});
out.push(['direct',direct,stream.PassThrough.prototype._transform.name,Object.hasOwn(stream.PassThrough.prototype._transform,'prototype')]);
console.log(JSON.stringify({complete:true,out}));
})().catch(e=>{console.error(e.stack);process.exitCode=1});
"#,
    );
    for observation in observations {
        let result: serde_json::Value = serde_json::from_slice(&observation.stdout).unwrap();
        assert_eq!(result["complete"], true);
    }
}

#[test]
fn implemented_cli_option_snapshots_tokenization_and_stream_iterator_policy_match_node() {
    for flags in [
        &["--no-warnings", "--expose-internals"][..],
        &[
            "--no-warnings",
            "--expose-internals",
            "--experimental-stream-iter",
        ][..],
    ] {
        compare_node_source_with_args(
            include_str!("../../node-tests/test-cli-options-stream-iter.js"),
            flags,
        );
    }
}

#[test]
fn stream_iterator_webidl_uses_genuine_original_abort_signal_brands() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-stream-iter-abort-brand.js"),
        &[
            "--no-warnings",
            "--expose-internals",
            "--experimental-stream-iter",
        ],
    );
}

#[test]
fn native_tcp_constructor_bind_and_inherited_stream_prototypes_match_node() {
    compare_node_file_source_with_args(
        include_str!("../../node-tests/test-native-tcp-constructor.js"),
        &["--no-warnings", "--expose-internals"],
    );
}

#[test]
fn native_stream_reads_and_synchronous_writes_project_real_buffers_and_state() {
    compare_node_file_source_with_args(
        include_str!("../../node-tests/test-native-tcp-stream.js"),
        &["--no-warnings", "--expose-internals"],
    );
}

#[test]
fn native_stream_pressure_completes_actual_write_request_once() {
    compare_node_file_source_with_args(
        include_str!("../../node-tests/test-native-tcp-async.js"),
        &["--no-warnings", "--expose-internals"],
    );
}

#[test]
fn native_stream_close_cancels_pending_write_before_handle_close() {
    compare_node_file_source_with_args(
        include_str!("../../node-tests/test-native-tcp-cancel.js"),
        &["--no-warnings", "--expose-internals"],
    );
}
