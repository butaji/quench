//! Node child-process conformance tests: http protocol.

use super::*;
regression!(http_agent_pool_names_preserve_property_reads_and_coercion);
regression!(http_response_preserves_http10_close_framing_raw_send_and_date_setting);
regression!(http_header_validators_preserve_metadata_coercions_errors_and_byte_rules);

#[test]
fn binary_http_response_views_match_the_node_oracle() {
    let source = r#"
const http = require('http');
const chunks = [Buffer.from([0,128,255,13,10]), new Uint8Array([9,1,254,8]).subarray(1,3)];
const server = http.Server((req,res) => { for (const chunk of chunks) res.write(chunk); res.write('ff','hex'); res.end(Buffer.from([0,255])); });
server.listen(0,'127.0.0.1',()=>http.get({host:'127.0.0.1',port:server.address().port},response=>{
  const body=[]; response.on('data',chunk=>body.push(chunk)); response.on('end',()=>{
    console.log(Buffer.concat(body).toString('hex'), Math.abs(Date.now()-Date.parse(response.headers.date)) < 5000, Object.getPrototypeOf(response.headers)===Object.prototype); server.close();
  });
}));
"#;
    let mut observations = Vec::new();
    for executable in ["node", env!("CARGO_BIN_EXE_run-parallel")] {
        let mut command = runner_command(executable);
        command.args(["-e", source]);
        let result =
            quench_node_test::case_process::observe_command(command, Duration::from_secs(10))
                .unwrap();
        assert_eq!(
            result.exit_code,
            Some(0),
            "{executable}: {:?}",
            result.stderr
        );
        observations.push(result.stdout);
    }
    assert_eq!(observations[0], b"0080ff0d0a01feff00ff true true\n");
    assert_eq!(observations[0], observations[1]);
}

const HEADERS_AND_HOST_CLONE_MARKERS_MATCH_THE_NODE_ORACLE_SOURCE: &str = r#"
const {markAsUncloneable}=require('worker_threads');
const globals=['File','FormData','Headers','Request','Response'].map(name=>{const d=Object.getOwnPropertyDescriptor(globalThis,name);return [name,d.writable,d.enumerable,d.configurable,typeof globalThis[name]]});
const h=new Headers([['X-Test',' a '],['x-test','b'],['set-cookie','a=1'],['set-cookie','b=2']]);
const rows=[globals,[...h],h.get('x-test'),h.has('X-Test'),h.getSetCookie()];
h.delete('X-Test'); rows.push(h.has('x-test'));
for (const [name,args] of [['has',[]],['set',['x']],['append',['a b','c']],['append',['x','a\nb']],['get',[Symbol()]]]) {
  try { h[name](...args); } catch(e) { rows.push([e.name,e.message]); }
}
const target=Object.freeze({x:1}); const before=Reflect.ownKeys(target); markAsUncloneable(target); markAsUncloneable(target);
rows.push(JSON.stringify(before)===JSON.stringify(Reflect.ownKeys(target)));
try { structuredClone({target}); } catch(e) { rows.push([e instanceof DOMException,e.name,e.code,e.message]); }
const getterError=new Error('getter'); const input={get x(){throw getterError}};
try {structuredClone(input)} catch(e) {rows.push(e===getterError)}
let saved;try{structuredClone(target)}catch(e){saved=e}
try{structuredClone({get x(){throw saved}})}catch(e){rows.push(e===saved)}
const array=[1,2];markAsUncloneable(array);rows.push(structuredClone(array));
console.log(JSON.stringify(rows));
"#;

#[test]
fn headers_and_host_clone_markers_match_the_node_oracle() {
    let mut observations = Vec::new();
    for executable in ["node", env!("CARGO_BIN_EXE_run-parallel")] {
        let mut command = runner_command(executable);
        command.args([
            "-e",
            HEADERS_AND_HOST_CLONE_MARKERS_MATCH_THE_NODE_ORACLE_SOURCE,
        ]);
        let result =
            quench_node_test::case_process::observe_command(command, Duration::from_secs(15))
                .unwrap();
        assert_eq!(
            result.exit_code,
            Some(0),
            "{executable}: {:?}",
            result.stderr
        );
        observations.push(result.stdout);
    }
    assert_eq!(observations[0], observations[1]);
}
regression!(native_http_status_reasons_preserve_mutable_map_coercion_errors_and_wire_bytes);
regression!(http_transfer_codings_match_node_default_error_order_and_wire_bytes);

#[test]
fn native_protocol_constants_derive_from_configured_sdk_headers_and_preserve_descriptors() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-native-protocol-constants.js"),
        &["--expose-internals", "--no-warnings"],
    );
}

#[test]
fn http_listening_derives_from_the_handle_and_close_cancels_pending_notification() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-http-listening-handle.js"),
        &[],
    );
}
