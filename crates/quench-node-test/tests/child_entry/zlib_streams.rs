//! Node child-process conformance tests: zlib streams.

use super::*;

#[test]
fn bounded_zlib_streams_match_node_roundtrips_and_close_lifecycle() {
    let source = r#"
const z=require('zlib');
const input=Buffer.from('hello bounded codecs '.repeat(4096));
const modes=[['gzip','gunzip'],['deflate','inflate'],['deflateRaw','inflateRaw'],
  ['brotliCompress','brotliDecompress'],['zstdCompress','zstdDecompress']];
function next() {
  if (!modes.length) return closeStream();
  const [compress,decompress]=modes.shift();
  const encoded=z[compress+'Sync'](input);
  const decoder=z['create'+decompress[0].toUpperCase()+decompress.slice(1)]();
  const chunks=[];
  decoder.on('data',chunk=>chunks.push(chunk));
  decoder.on('end',()=>{console.log(decompress,Buffer.concat(chunks).equals(input));next();});
  decoder.end(encoded);
}
function closeStream() {
const closed=z.createGzip();
closed.on('data',()=>closed.close());
closed.on('close',()=>console.log('closed',closed.destroyed));
closed.end(input);
}
next();
"#;
    compare_node_stream_source(source);
}

#[test]
fn zlib_crc32_and_bounded_sync_inputs_match_node_errors_and_bytes() {
    let source = r#"
const z=require('zlib');
for (const data of ['hello',Buffer.from([0,127,128,255]),new Uint16Array([256,513]),new DataView(new Uint8Array([8,9]).buffer)])
  for (const seed of [undefined,0,1,4294967295]) console.log(z.crc32(data,seed));
for (const data of [undefined,null,true,1,[],{},function named(){},new ArrayBuffer(2)])
  try{z.crc32(data)}catch(e){console.log(e.name,e.code,e.message)}
for (const seed of [null,true,{},'0',-1,1.5,Infinity,NaN,4294967296])
  try{z.crc32('hello',seed)}catch(e){console.log(e.name,e.code,e.message)}
console.log(z.crc32.name,z.crc32.length,!!z.crc32.prototype);
for (const data of [undefined,null,true,1,[],{},function named(){}])
  try{z.deflateSync(data)}catch(e){console.log(e.name,e.code,e.message)}
for (const data of [new Uint16Array([256,513]),new DataView(new Uint8Array([8,9]).buffer),new Uint8Array([1,2]).buffer])
  console.log(z.inflateSync(z.deflateSync(data)).toString('hex'));
const encoded=z.brotliCompressSync(Buffer.alloc(256));
for (const limit of [64,128.5,256,undefined,NaN,null,'64',0,Infinity])
  try{console.log('length',z.brotliDecompressSync(encoded,{maxOutputLength:limit}).length)}
  catch(e){console.log(e.name,e.code,e.message)}
console.log(z.gunzipSync(Buffer.concat([z.gzipSync('abc'),z.gzipSync('def')])).toString());
"#;
    compare_node_stream_source(source);
}

#[test]
fn zlib_callback_exceptions_escape_once_after_initial_jobs() {
    let source = r#"
const z=require('zlib');
let tick=false,promise=false,count=0;
const marker={};
process.nextTick(()=>tick=true);
Promise.resolve().then(()=>promise=true);
process.on('uncaughtException',error=>console.log('uncaught',error===marker,count));
z.gzip('callback',function(error,buffer){
  count++;console.log('done',error===null,z.gunzipSync(buffer).toString(),tick,promise,this===globalThis);
  throw marker;
});
"#;
    compare_node_stream_source(source);
}

#[test]
fn zlib_options_match_node_ranges_parameters_and_getter_order() {
    let source = r#"
const z=require('zlib');
const fractional=z.createDeflate({level:1.5,strategy:1.5});console.log(fractional._level,fractional._strategy);fractional.destroy();
for (const mode of ['Gzip','Gunzip','Deflate','InflateRaw']) {
  for (const name of ['windowBits','level','memLevel','strategy','chunkSize','flush','finishFlush','maxOutputLength','rejectGarbageAfterEnd','dictionary']) {
    for (const value of [undefined,NaN,null,'bad',-Infinity,0,1.5,10000]) {
      try { const engine=new z[mode]({[name]:value});engine.destroy();console.log(mode,name,String(value),'ok'); }
      catch(e){ console.log(mode,name,String(value),e.name,e.code,e.message); }
    }
  }
}
for (const mode of ['BrotliCompress','ZstdCompress']) {
  for (const params of [{'10000':0},{'0':0,'00':0},{'0':'bad'}]) {
    try{new z[mode]({params});console.log(mode,'ok')}
    catch(e){console.log(mode,e.name,e.code,e.message)}
  }
}
for (const mode of ['Gzip','Gunzip','BrotliCompress']) {
  const trace=[];
  const opts={};
  for(const name of ['windowBits','level','memLevel','strategy','params','dictionary','chunkSize','flush','finishFlush','maxOutputLength','rejectGarbageAfterEnd','info'])
    Object.defineProperty(opts,name,{get(){trace.push(name);return undefined}});
  const engine=new z[mode](opts);engine.destroy();console.log(mode,JSON.stringify(trace));
}
"#;
    compare_node_stream_source(source);
}

#[test]
fn zlib_info_returns_captured_engines_and_preserves_handle_lifecycle() {
    let source = r#"
const z=require('zlib');
const result=z.gzipSync('hello',{info:true});
console.log(Buffer.isBuffer(result.buffer),result.engine instanceof z.Gzip,result.engine.destroyed,result.engine._closed,result.engine.bytesWritten);
const trace=[];
const options={get level(){trace.push('level');return 1},get maxOutputLength(){trace.push('max');return 1000},info:true};
z.gzip('hello',options,function callback(error,result){
  console.log(error===null,Buffer.isBuffer(result.buffer),result.engine===this,this.destroyed,this._closed,this.cb===callback,z.gunzipSync(result.buffer).toString(),JSON.stringify(trace));
});
options.info=false;
"#;
    compare_node_stream_source(source);
}

#[test]
fn native_brotli_streaming_bytes_dictionaries_and_errors_match_node() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-native-brotli-streaming.js"),
        &[
            "--no-warnings",
            "--expose-internals",
            "--experimental-stream-iter",
        ],
    );
}

#[test]
fn native_zstd_streaming_frames_dictionaries_pledges_and_errors_match_node() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-native-zstd-streaming.js"),
        &[
            "--no-warnings",
            "--expose-internals",
            "--experimental-stream-iter",
        ],
    );
}
