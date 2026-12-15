//! Node child-process conformance tests: streams.

use super::*;
regression!(stream_defaults_match_node_mutation_descriptors_and_validation);

const CONSOLE_WRITE_ERROR_POLICY_PRESERVES_IDENTITY_AND_GUARDS_STREAM_ERRORS_SOURCE: &str = r#"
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

#[test]
fn console_write_error_policy_preserves_identity_and_guards_stream_errors() {
    const SOURCE: &str =
        CONSOLE_WRITE_ERROR_POLICY_PRESERVES_IDENTITY_AND_GUARDS_STREAM_ERRORS_SOURCE;
    assert!(!compare_node_source_within(SOURCE, &[], Duration::from_secs(5))[0].stdout.is_empty());
}
regression!(stream_emit_close_option_suppresses_only_close_and_preserves_destroy_errors);
regression!(native_socket_paused_accept_defers_actual_reads_until_resume);
regression!(stream_resume_preserves_readable_listener_buffer_ownership);
regression!(stream_explicit_flowing_false_prevents_automatic_data_resume);
regression!(native_stream_duplex_pair_preserves_metadata_demand_finish_and_peer_destruction);
regression!(native_stream_emitters_preserve_capture_flags_limits_and_domain_owner);
regression!(canonical_web_streams_share_globals_and_preserve_byte_and_abort_algorithms);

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
    assert_node_pair_matches(&observations, |observation| {
        let result: serde_json::Value = serde_json::from_slice(&observation.stdout).unwrap();
        assert_eq!(result["complete"], true);
    });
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
