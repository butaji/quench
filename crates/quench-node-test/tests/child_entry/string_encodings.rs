//! Node child-process conformance tests: string encodings.

use super::*;

#[test]
fn util_text_operations_match_node_without_utf16_loss() {
    let source = r#"
      const util = require('util');
      const texts = ['', 'plain', '\x1b', '\x1b[', '\x1b[31mred\x1b[0m',
        '\x1b(Btext', '\x9b2Jtext', '\x1b]8;;https://a/b?x=1&y=2\x07link\x1b]8;;\x07',
        '\x1b]8;;https://a\x1b\\link\x1b]8;;\x1b\\', '\ud800\x1b[31m\udfff',
        '\x1b[99999mtext', '\x1b[31☃text', '\x1b]unterminated', '😀\x1b[0m😀',
        '\x1b]8;;https://example.com/(foo\x07label\x1b]8;;\x07',
        '\x1b]8;;https://example.com/foo)bar\x9clabel\x1b]8;;\x9c',
        '\x1b[38:2:255:0:0mHello\x1b[0m', '\x1b[4:3mUnderline\x1b[4:0m'];
      console.log(JSON.stringify(texts.map(text=>util.stripVTControlCharacters(text))));
      const envs = ['', 'Z=1\nA=2\nZ=3', 'A=1#comment\nB=x #rest',
        'A=`x\\n`\nB="x\\n\\r"\nC=\'x\\n\'', 'A="one\ntwo"\nB=three',
        'bad key=x\n1key=y\n=value\nexport   Z=z', 'A=\nB=2', 'A="unterminated\nB=2',
        'A=x\r\nB=y\r\n', '\t #comment\n X = y ', 'A="a"ignored\nB=b'];
      console.log(JSON.stringify(envs.map(text=> {
        const result=util.parseEnv(text);
        return [Object.getPrototypeOf(result)===null,Object.entries(result),
          Object.values(Object.getOwnPropertyDescriptors(result)).map(d=>[d.writable,d.enumerable,d.configurable])];
      })));
      const fs = require('fs');
      for (const key of ['QUENCH_ORACLE_A','QUENCH_ORACLE_B','QUENCH_ORACLE_C']) delete process.env[key];
      fs.writeFileSync('oracle.env', 'QUENCH_ORACLE_A=first\nQUENCH_ORACLE_A=last#comment\nQUENCH_ORACLE_B="one\\ntwo"\nQUENCH_ORACLE_C=`keep\\n`');
      process.loadEnvFile('oracle.env');
      console.log(JSON.stringify(['QUENCH_ORACLE_A','QUENCH_ORACLE_B','QUENCH_ORACLE_C'].map(key=>process.env[key])));
      console.log(JSON.stringify(['stripVTControlCharacters','parseEnv'].map(name=>[
        util[name].name,util[name].length,
        [undefined,null,{},[],42,true,1n,Symbol('x')].map(value=>{
          try{util[name](value);return 'pass'}catch(e){return [e.name,e.code,e.message]}
        })])));
    "#;
    let directory = tempfile::tempdir().unwrap();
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
    assert_eq!(
        String::from_utf8_lossy(&observations[0].stdout),
        String::from_utf8_lossy(&observations[1].stdout)
    );
}

#[test]
fn binary_base64_globals_preserve_utf16_coercion_validation_and_identity() {
    compare_node_stream_source(
        r#"
const assert=require('node:assert'),buffer=require('node:buffer');
assert.strictEqual(buffer.btoa,btoa);assert.strictEqual(buffer.atob,atob);
assert.strictEqual(btoa.name,'btoa');assert.strictEqual(atob.name,'atob');
assert.strictEqual(btoa.length,1);assert.strictEqual(atob.length,1);
const bytes=String.fromCharCode(...Array.from({length:256},(_,i)=>i));
assert.strictEqual(atob(btoa(bytes)),bytes);
assert.strictEqual(btoa(undefined),'dW5kZWZpbmVk');assert.strictEqual(btoa(null),'bnVsbA==');
for(const value of ['\ud800','\udfff','\u0100','💩'])assert.throws(()=>btoa(value),e=>e.name==='InvalidCharacterError'&&e.code===5&&e.message==='Invalid character');
for(const value of ['-A','_A','AA=','AAAA=','A===','AAAA\v','AAAA\u00a0'])assert.throws(()=>atob(value),e=>e.name==='InvalidCharacterError'&&e.code===5&&e.message==='Invalid character');
for(const value of ['A','AAAAA',undefined])assert.throws(()=>atob(value),e=>e.message==='The string to be decoded is not correctly encoded.');
assert.strictEqual(atob(' A A == \n\t\r\f'),'\0');assert.strictEqual(atob('AB'),'\0');
let calls=0;assert.strictEqual(btoa({[Symbol.toPrimitive](hint){assert.strictEqual(hint,'string');calls++;return 'A'}}),'QQ==');assert.strictEqual(calls,1);
assert.throws(()=>btoa(Symbol('x')),TypeError);assert.throws(()=>atob(Symbol('x')),TypeError);
assert.throws(()=>btoa(),e=>e.code==='ERR_MISSING_ARGS');assert.throws(()=>atob(),e=>e.code==='ERR_MISSING_ARGS');
assert(new btoa('A') instanceof btoa);assert(new atob('QQ==') instanceof atob);
const original=DOMException;globalThis.DOMException=function(){throw Error('replacement used')};
assert.throws(()=>atob('!'),e=>e instanceof original&&e.name==='InvalidCharacterError');globalThis.DOMException=original;
console.log(JSON.stringify([btoa(bytes),atob('SGVsbG8=')]));
"#,
    );
}

#[test]
fn buffer_string_encoding_uses_intrinsic_bytes_without_guest_iterator_hooks() {
    const SOURCE: &str = r#"
const {Buffer}=require('buffer'),assert=require('assert'),result=[];
const originalArrayIterator=Array.prototype[Symbol.iterator],originalTypedIterator=Uint8Array.prototype[Symbol.iterator],OriginalUint8Array=Uint8Array;
let arrayCalls=0,typedCalls=0,constructorCalls=0;
const poisonArray=function(){arrayCalls++;throw new Error('array iterator consulted')};
const poisonTyped=function(){typedCalls++;throw new Error('typed iterator consulted')};
const poisonConstructor=function(){constructorCalls++;throw new Error('global Uint8Array consulted')};
const inputs=[['007f80ff','hex'],['007f80ffx','hex'],['a','hex'],['hé🙂\ud800','utf8'],['\x00\x7f\x80\xff','latin1'],['AH+A/w==','base64']];
for(let i=0;i<inputs.length;i++) {
 let buffer;
 try {
  Array.prototype[Symbol.iterator]=poisonArray;
  OriginalUint8Array.prototype[Symbol.iterator]=poisonTyped;
  globalThis.Uint8Array=poisonConstructor;
  buffer=Buffer.from(inputs[i][0],inputs[i][1]);
 } finally {
  Array.prototype[Symbol.iterator]=originalArrayIterator;
  OriginalUint8Array.prototype[Symbol.iterator]=originalTypedIterator;
  globalThis.Uint8Array=OriginalUint8Array;
 }
 assert(Buffer.isBuffer(buffer));assert.strictEqual(Object.getPrototypeOf(buffer),Buffer.prototype);
 if(typeof globalThis.gc==='function') globalThis.gc();
 const copy=Buffer.from(inputs[i][0],inputs[i][1]);
 if(buffer.length){const byte=copy[0];buffer[0]^=255;assert.strictEqual(copy[0],byte);buffer[0]^=255;}
 result.push([inputs[i][1],buffer.toString('hex'),buffer.length]);
}
assert.strictEqual(arrayCalls,0);assert.strictEqual(typedCalls,0);assert.strictEqual(constructorCalls,0);
console.log(JSON.stringify([result,arrayCalls,typedCalls,constructorCalls]));
"#;
    let observations = ["node", env!("CARGO_BIN_EXE_run-parallel")].map(|executable| {
        let mut command = Command::new(executable);
        command.args(["--expose-gc", "-e", SOURCE]);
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
fn buffer_private_encoding_does_not_consult_typed_length_or_subarray_hooks() {
    const SOURCE: &str = r#"
const {Buffer}=require('buffer'),assert=require('assert'),result=[];
const originalLength=Object.getOwnPropertyDescriptor(Uint8Array.prototype,'length'),originalSubarray=Uint8Array.prototype.subarray,marker={};
let length,encoded;
try {
 Object.defineProperty(Uint8Array.prototype,'length',{configurable:true,get(){throw marker}});
 encoded=Buffer.from('hé','utf8');
 length=Buffer.byteLength('hé','utf8');
} finally {
 if(originalLength)Object.defineProperty(Uint8Array.prototype,'length',originalLength);else delete Uint8Array.prototype.length;
}
assert.strictEqual(length,3);result.push(length,encoded.toString('hex'));
const target=Buffer.alloc(8);
let written;
try {
 Uint8Array.prototype.subarray=function(){throw marker};
 written=target.write('abc');
} finally {
 Uint8Array.prototype.subarray=originalSubarray;
}
assert.strictEqual(written,3);result.push(written,target.toString('hex'));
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
fn string_repeat_node_limit_errors_and_lazy_lengths_match_node() {
    compare_node_stream_source(
        r#"
const assert=require('assert');const limit=require('buffer').constants.MAX_STRING_LENGTH;const out=[];
for(const count of [-0.5,-0,NaN,undefined,0,1,2]){out.push([String(count),'xy'.repeat(count)]);}
assert.strictEqual('x'.repeat(limit).length,limit);
assert.strictEqual('x'.repeat(70000000).repeat(2).length,140000000);
for(const input of ['x','xy','日']){const count=Math.floor(limit/input.length)+1;try{input.repeat(count);out.push('accepted');}catch(e){out.push([e.name,e.message]);}}
for(const count of [-1,-1.5,Infinity,-Infinity]){try{'x'.repeat(count);out.push('accepted');}catch(e){out.push([e.name,e.message]);}}
const order=[];const receiver={toString(){order.push('receiver');return 'xy';}};const count={valueOf(){order.push('count');return -0.5;}};out.push([String.prototype.repeat.call(receiver,count),order]);
console.log(JSON.stringify(out));
"#,
    );
}

#[test]
fn native_buffer_search_matches_node_offsets_bounds_encodings_and_original_hooks() {
    compare_node_stream_source(
        r#"
"use strict";
const out=[],buffer=Buffer.from('abcabc');
for(const name of ['indexOf','lastIndexOf','includes']) {
 const d=Object.getOwnPropertyDescriptor(Buffer.prototype,name);out.push([name,d.value.name,d.value.length,d.writable,d.enumerable,d.configurable,Object.hasOwn(d.value,'prototype')]);
 for(const value of ['a','bc','',Buffer.from('bc'),new Uint8Array([99]),97,NaN,-1])
  for(const offset of [undefined,-Infinity,-10,-1,-0.5,0,1,2.5,5,Infinity,NaN,null])
   for(const end of [undefined,0,2,4,100,-1,'utf8']) out.push(buffer[name](value,offset,end));
 const log=[],offset={[Symbol.toPrimitive](hint){log.push(hint);return 1;}};out.push(buffer[name]('a',offset),log);
 const marker={};try{buffer[name]('a',{valueOf(){throw marker;}});}catch(error){out.push(error===marker);}
 for(const value of [()=>{}, {}, [], null,undefined,true,Symbol('x'),1n]){try{buffer[name](value);out.push('accepted');}catch(error){out.push([error.name,error.code,error.message]);}}
 for(const call of [()=>buffer[name]({},0),()=>buffer[name]('a',0,'unknown'),()=>Buffer.prototype[name].call({},'a'),()=>buffer[name]('a',Symbol('x')),()=>buffer[name]('a',1n)]) {try{call();out.push('accepted');}catch(error){out.push([error.name,error.code||null]);}}
}
for(const name of ['indexOf','lastIndexOf','includes']) {
 const b=Buffer.from('aβaβ','utf16le');
 for(const needle of ['a','β','',Buffer.from('β','utf16le')])
  for(const offset of [-10,-1,0,1,2,3,5,20]) for(const end of [undefined,0,3,7,100]) out.push(b[name](needle,offset,end,'utf16le'));
 out.push(buffer[name](Buffer.from('a'),0,undefined,'unknown'));
 const encoding={valueOf(){return 'utf8';}};out.push(buffer[name]('a',0,undefined,encoding));
 const b2=Buffer.from('xxx');out.push(b2[name]('a',{valueOf(){b2[1]=97;return 0;}}));
}
const aligned=Buffer.from('aβaβ','utf16le');
out.push(aligned.indexOf('a',1,undefined,'utf16le'));
out.push(aligned.indexOf(Buffer.from('a','utf16le'),1,undefined,'utf16le'));
out.push(aligned.includes('a',5,undefined,'utf16le'));
console.log(JSON.stringify(out));
"#,
    );
}

#[test]
fn native_buffer_write_preserves_overloads_encodings_bounds_backing_and_hooks() {
    compare_node_stream_source(
        r#"
'use strict';
const B=require('buffer').Buffer,out=[];
const fn=B.prototype.write,descriptor=Object.getOwnPropertyDescriptor(B.prototype,'write');
out.push([fn.name,fn.length,Object.hasOwn(fn,'prototype'),descriptor.writable,descriptor.enumerable,descriptor.configurable]);
const values=[undefined,null,0,NaN,-1,1.1,Infinity,'abc',1n,Symbol('x'),{}];
const cases=[['abc'],['abc',2,8],['abc',2,9],['abc','utf8'],['abc','utf8',2],['abc',undefined,Symbol('ignored'),'bogus']];
for(const value of values){cases.push(['abc',value],['abc',0,value],['abc',0,2,value],[value]);}
for(const args of cases){const b=B.alloc(8,0x7f);try{out.push(['call',cases.indexOf(args),fn.apply(b,args),Array.from(b)])}catch(e){out.push(['call',cases.indexOf(args),e.name,e.code,e.message,Array.from(b)])}}
for(const encoding of ['utf8','utf16le','hex','base64','latin1','ascii','UTF-8'])for(const value of ['abc','aé😀z','fffff','YWJjZA=='])for(let length=0;length<=8;length++){
 const b=B.alloc(8,0x7f);try{out.push([encoding,value,length,fn.call(b,value,2,length,encoding),Array.from(b)])}catch(e){out.push([encoding,value,length,e.name,e.code,e.message])}
}
for(const receiver of [new Uint8Array(8),new Uint16Array(4),new BigUint64Array(1),new DataView(new ArrayBuffer(8)),{},null])try{out.push(['receiver',fn.call(receiver,'ab',0,2),ArrayBuffer.isView(receiver)?Array.from(new Uint8Array(receiver.buffer)):null])}catch(e){out.push(['receiver',e.name,e.code,e.message])}
const hooks=[];const b=B.alloc(8);Object.defineProperty(b,'length',{get(){throw new Error('shadow length')}});Object.defineProperty(b,'buffer',{get(){throw new Error('shadow buffer')}});Object.defineProperty(b,'byteOffset',{get(){throw new Error('shadow offset')}});
const encoding={[Symbol.toPrimitive](hint){hooks.push(hint);return 'utf8'}};try{out.push(['hooks',fn.call(b,'abc',1,5,encoding),hooks,Array.from(b)])}catch(e){out.push(['hooks',e.name,e.message,hooks])}

for(const enc of ['utf8','ascii','latin1','utf16le','hex','base64']){
 const value=enc==='hex'?'6162':enc==='base64'?'YWI=':'ab';
 const b=B.alloc(8),events=[];Object.defineProperty(b,'byteLength',{get(){events.push('byteLength');return {valueOf(){events.push('number');return 8}}}});
 try{out.push(['byte-length-hooks',enc,fn.call(b,value,1,4,enc),events,Array.from(b)])}catch(e){out.push(['byte-length-hooks',enc,e.name,e.code,e.message,events])}
}
{const b=B.alloc(2);structuredClone(b.buffer,{transfer:[b.buffer]});try{out.push(['detached',fn.call(b,'abc')])}catch(e){out.push(['detached',e.name,e.code,e.message])}}

for(const mode of ['primitive','string','inspect']){
 const events=[];const encoding=mode==='primitive'?{[Symbol.toPrimitive](hint){events.push(hint);return 'unknown'}}:mode==='string'?{valueOf(){events.push('valueOf');return 'unknown'},toString(){events.push('toString');return 'display'}}:{valueOf(){events.push('valueOf');return 'unknown'},[Symbol.for('nodejs.util.inspect.custom')](){events.push('inspect');return 'custom'}};
 try{out.push(['unknown-hooks',mode,fn.call(B.alloc(8),'x',0,4,encoding),events])}catch(e){out.push(['unknown-hooks',mode,e.name,e.code,e.message,events])}
}
console.log(JSON.stringify(out));
"#,
    );
}

#[test]
fn native_buffer_string_conversion_preserves_bounds_metadata_encodings_and_original_hooks() {
    compare_node_stream_source(
        r#"
const B=require('buffer').Buffer,out=[],hooks=[];
function record(tag,fn){hooks.length=0;try{const value=fn();out.push([tag,'ok',typeof value==='string'?Array.from(value,c=>c.codePointAt(0)):value,hooks.slice()])}catch(e){out.push([tag,e.name,e.code,e.message,hooks.slice()])}}
for(const n of ['toString','toLocaleString','asciiSlice','base64Slice','base64urlSlice','latin1Slice','hexSlice','ucs2Slice','utf8Slice']){const f=B.prototype[n];record(['shape',n],()=>[f.name,f.length,Object.hasOwn(f,'prototype'),Object.getOwnPropertyDescriptor(B.prototype,n).enumerable])}
record('alias',()=>B.prototype.toString===B.prototype.toLocaleString);
const b=B.from([0,65,127,128,195,169,255,0,216]);
for(const enc of [undefined,'utf8','hex','base64','base64url','latin1','ascii','utf16le','bogus','\ud800',null,false,0,Symbol('enc'),{toString(){hooks.push('encoding');return 'hex'}}])for(const start of [undefined,-1,0,1,1.5,20,NaN,Infinity,'2',1n])record(['toString',typeof enc,String(enc),typeof start,String(start)],()=>b.toString(enc,start));
for(const start of [undefined,-1,0,2,2.9,20,NaN,Infinity,'2',null,1n,{valueOf(){hooks.push('start');return 2}}])for(const end of [undefined,-1,0,4,4.9,20,NaN,Infinity,'5',null,1n,{valueOf(){hooks.push('end');return 5}}])record(['range',typeof start,String(start),typeof end,String(end)],()=>b.toString('hex',start,end));
for(const value of [{length:0},Object.create(B.prototype),new Uint8Array([65,66]),new Uint16Array([65,66]),new DataView(new ArrayBuffer(2)),null,undefined])for(const args of [[],['hex'],['hex',20],['bogus',0,0]])record(['receiver',Object.prototype.toString.call(value),args],()=>B.prototype.toString.apply(value,args));
for(const n of ['asciiSlice','base64Slice','base64urlSlice','latin1Slice','hexSlice','ucs2Slice','utf8Slice'])for(const start of [undefined,-1,-0.5,-1.5,0,1,1.5,20,NaN,Infinity,-Infinity,2**63,2**64,'2',1n,Symbol('index')])for(const end of [undefined,-1,0,4,20,NaN,'5',1n])record([n,typeof start,String(start),typeof end,String(end)],()=>B.prototype[n].call(b,start,end));
const own=B.from([65,66,67]);Object.defineProperty(own,'length',{get(){hooks.push('length');return 1}});own.subarray=()=>{throw Error('public subarray')};
for(const args of [[],[undefined],['hex'],['hex',0,2]])record(['original-hooks',args],()=>own.toString(...args));
console.log(JSON.stringify(out));
"#,
    );
}

#[test]
fn native_buffer_string_slices_preserve_detached_views_and_original_conversion_errors() {
    compare_node_stream_source(
        r#"
const out=[],marker={},hooks=[];function check(tag,fn){hooks.length=0;try{const v=fn();out.push([tag,'ok',v,hooks.slice()])}catch(e){out.push([tag,e.name,e.code,e.message,e===marker,hooks.slice()])}}
for(const detach of [false,true]){const ab=new ArrayBuffer(4);new Uint8Array(ab).set([65,66,67,68]);const dv=new DataView(ab);if(detach)structuredClone(ab,{transfer:[ab]});for(const method of ['utf8Slice','hexSlice'])check([method,'dv',detach],()=>Buffer.prototype[method].call(dv,{valueOf(){hooks.push('start');throw marker}}));}
const rab=new ArrayBuffer(8,{maxByteLength:16}),dv=new DataView(rab,4,4);rab.resize(2);check('oob-dv',()=>Buffer.prototype.hexSlice.call(dv,0,4));
const b=Buffer.from([65,66,67,68]);check('changing-start',()=>b.toString('hex',{valueOf(){hooks.push('start');return hooks.length}}));
for(const position of ['start','end','encoding'])check(['throw',position],()=>b.toString(position==='encoding'?{toString(){throw marker}}:'hex',position==='start'?{valueOf(){throw marker}}:0,position==='end'?{valueOf(){throw marker}}:4));
const constants=require('buffer').constants;check('limit-export-isolation',()=>{try{constants.MAX_STRING_LENGTH=0}catch{}return b.toString('hex')});for(const name of ['MAX_LENGTH','MAX_STRING_LENGTH'])check(['constant',name],()=>Object.getOwnPropertyDescriptor(constants,name));console.log(JSON.stringify(out));"#,
    );
}

#[test]
fn native_encoding_and_array_buffer_copy_match_stable_slots_and_byte_ranges() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-native-encoding-bytes.js"),
        &["--no-warnings", "--expose-internals"],
    );
}

#[test]
fn uri_globals_preserve_node_error_messages_and_utf16() {
    compare_node_stream_source(
        r#"
const assert=require('node:assert'),out=[];
for(const name of ['encodeURI','encodeURIComponent'])for(const value of ['\ud800','\udfff','a\ud800b'])assert.throws(()=>globalThis[name](value),e=>{out.push([name,e.name,e.message,e.code??null]);return e instanceof URIError&&e.message==='URI malformed'});
for(const name of ['decodeURI','decodeURIComponent'])for(const value of ['%','%0','%ZZ','%FF','%C0%80','%ED%A0%80','%F4%90%80%80','%E2%82','%E2x%82%AC'])assert.throws(()=>globalThis[name](value),e=>{out.push([name,e.name,e.message,e.code??null]);return e instanceof URIError&&e.message==='URI malformed'});
assert.strictEqual(decodeURIComponent('\ud800'),'\ud800');assert.strictEqual(decodeURIComponent('%F0%90%80%80'),'𐀀');assert.strictEqual(decodeURI('%2f'),'%2f');assert.strictEqual(decodeURIComponent('%2f'),'/');
console.log(JSON.stringify(out));
"#,
    );
}

#[test]
fn write_sync_raw_views_positions_encoding_fallbacks_and_native_errors_match_node() {
    compare_node_stream_source(
        r#"
const fs=require('node:fs'),os=require('node:os'),path=require('node:path'),out=[];
const dir=fs.mkdtempSync(path.join(os.tmpdir(),'quench-write-policy-')),file=path.join(dir,'file');
function error(e){return ['error',e.name,e.code??null,e.syscall??null,e.message,Reflect.ownKeys(e).filter(k=>k!=='stack').map(String),Reflect.ownKeys(Object.getPrototypeOf(e)).map(String)]}
try{
 for(const kind of ['Uint8Array','Uint16Array','Int32Array','DataView']){
  fs.writeFileSync(file,'--------');const fd=fs.openSync(file,'r+'),backing=new ArrayBuffer(12),view=kind==='DataView'?new DataView(backing,4,8):new globalThis[kind](backing,4,8/globalThis[kind].BYTES_PER_ELEMENT);new Uint8Array(backing).set([65,66,67,68,69,70,71,72],4);
  for(const name of ['buffer','byteOffset','subarray'])Object.defineProperty(view,name,{get(){throw new Error('public '+name)}});
  try{out.push([kind,fs.writeSync(fd,view,2,4,1),fs.readFileSync(file,'utf8')])}catch(e){out.push([kind,error(e)])}finally{fs.closeSync(fd)}
 }
 for(const position of [undefined,null,-1,-2,0,1,1.5,NaN,Infinity,Number.MAX_SAFE_INTEGER+1,'2',2n,{}]){
  fs.writeFileSync(file,'abcdef');const fd=fs.openSync(file,'r+');try{fs.readSync(fd,Buffer.alloc(3),0,3,null);out.push(['position',typeof position,(()=>{try{return fs.writeSync(fd,'X',position,'utf8')}catch(e){return error(e)}})(),fs.readFileSync(file,'utf8'),fs.readFileSync(fd,'utf8')])}finally{fs.closeSync(fd)}
 }
 for(const data of [{},null,1,new Uint8Array(0),'x'])for(const fd of [-1,{},999999])try{out.push(['fd',fs.writeSync(fd,data,0,0,0)])}catch(e){out.push(error(e))}
 for(const encoding of [undefined,null,'','bad','buffer','hex','HEX',1,{},Symbol('encoding')]){
  fs.writeFileSync(file,'');const fd=fs.openSync(file,'r+');try{out.push(['encoding',(()=>{try{return fs.writeSync(fd,'éA',null,encoding)}catch(e){return error(e)}})(),Array.from(fs.readFileSync(file))])}finally{fs.closeSync(fd)}
 }
}finally{fs.rmSync(dir,{recursive:true,force:true})}console.log(JSON.stringify(out));
"#,
    );
}

#[cfg(unix)]
#[test]
fn os_user_info_reads_account_records_and_native_encodings_without_public_hooks() {
    compare_node_stream_source(
        r#"
const os=require('node:os'),out=[];
const original=Buffer.from;Buffer.from=()=>{throw Error('public Buffer.from')};
try{
 for(const encoding of [undefined,'utf8','UTF-8','hex','base64','base64url','ascii','latin1','binary','utf16le','ucs2','buffer','BUFFER','not-encoding',null,0,false,{},new String('hex')]){
  const events=[],value=os.userInfo({get encoding(){events.push('encoding');return encoding}});
  out.push([events,Object.getPrototypeOf(value)===null,Object.keys(value),value]);
 }
 for(const options of [undefined,null,1,'hex',()=>{}])out.push(os.userInfo(options));
 for(const thrown of [17,'error',Symbol.for('marker'),new Error('getter')]){
  try{os.userInfo({get encoding(){throw thrown}})}catch(e){out.push(e===thrown)}
 }
 const environment=process.env;
 for(const home of ['', '/different-home','😀///']){process.env.HOME=home;out.push([os.homedir(),os.userInfo().homedir])}
 delete process.env.HOME;out.push([os.homedir(),os.userInfo().homedir]);
}finally{Buffer.from=original}
console.log(JSON.stringify(out));
"#,
    );
}

#[test]
fn stack_function_names_follow_mutation_after_capture_and_preserve_utf16_without_getters() {
    compare_node_source_with_args(
        r#"
let calls=0;Error.prepareStackTrace=(_,frames)=>frames.slice(0,2);
function Original(){return new Error};const error=Original();Object.defineProperty(Original,'name',{value:'Changed'});
const sites=error.stack,out=[sites[0].getFunctionName()];
Object.defineProperty(Original,'name',{value:'Later'});out.push(sites[0].getFunctionName(),sites[0].toString());
Object.defineProperty(Original,'name',{value:'\ud800'});out.push(sites[0].getFunctionName());
Object.defineProperty(Original,'name',{get(){calls++;throw Error('name getter')}});out.push(sites[0].getFunctionName(),sites[1].getFunctionName()===null,calls);
Object.defineProperty(Original,'name',{value:'\0Public'});out.push(sites[0].getFunctionName());
Object.defineProperty(Original,'name',{value:''});out.push(sites[0].getFunctionName()===null);
console.log(JSON.stringify(out));
"#,
        &[],
    );
}

#[test]
fn errors_and_stack_rendering_preserve_utf16_and_capture_targets_observe_original_getters() {
    compare_node_source_with_args(
        r#"
const out=[];for(const [C,args] of [[Error,[]],[TypeError,[]],[RangeError,[]],[AggregateError,[[]]],[SuppressedError,[1,2]]]){
 const error=new C(...args,'\ud800');out.push(error.message,error.toString(),error.stack.split('\n')[0]);
}
out.push(Error.prototype.toString.call({name:'\ud800',message:'\udfff'}));
for(const object of [{name:'Custom',message:'text'},{name:'',message:'text'},{},{get name(){throw 17},message:'text'}]){
 Error.captureStackTrace(object);try{out.push(object.stack.split('\n')[0])}catch(e){out.push(['threw',e])}
}
let calls=[];const target={get name(){calls.push('name');return {toString(){calls.push('name string');return '\ud800'}}},get message(){calls.push('message');return {toString(){calls.push('message string');return '\udfff'}}}};
Error.captureStackTrace(target);const first=target.stack;out.push(first.split('\n')[0],target.stack===first,calls);
Error.prepareStackTrace=(_,frames)=>frames[0].toString();function Frame(){return new Error};Object.defineProperty(Frame,'name',{value:'\ud800'});out.push(Frame().stack);
console.log(JSON.stringify(out));
"#,
        &[],
    );
}

#[test]
fn source_positions_use_javascript_line_terminators_and_utf16_columns() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-source-line-terminators.js"),
        &[],
    );
}
