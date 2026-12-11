//! Node child-process conformance tests: buffer construction.

use super::*;

#[test]
fn buffer_alloc_supports_construction_and_ordinary_calls() {
    compare_node_stream_source(
        r#"
const assert=require('assert');
assert.strictEqual(Buffer.alloc.length,3);
for(const value of [Buffer.alloc(5,'ab'),new Buffer.alloc(5,'ab'),Reflect.construct(Buffer.alloc,[5,'ab'],function Other(){})]) {
  assert(Buffer.isBuffer(value));assert.strictEqual(value.toString(),'ababa');
  assert.strictEqual(Object.getPrototypeOf(value),Buffer.prototype);
}
assert.throws(()=>new Buffer.alloc(-1),{code:'ERR_OUT_OF_RANGE'});
console.log('constructible-alloc');
"#,
    );
}

#[test]
fn buffer_pool_size_preserves_public_configuration_and_legacy_numeric_construction() {
    compare_node_stream_source(
        r#"
const B=require('buffer').Buffer,out=[];
const d=Object.getOwnPropertyDescriptor(B,'poolSize');
out.push([d.value,d.writable,d.enumerable,d.configurable]);
const emit=process.emitWarning;process.emitWarning=()=>{};
const b=new B(B.poolSize);out.push([b.length,b.parent instanceof ArrayBuffer]);
B.poolSize=128;out.push(B.poolSize);delete B.poolSize;out.push(Object.hasOwn(B,'poolSize'));
Object.defineProperty(B,'poolSize',d);out.push(B.poolSize);
process.emitWarning=emit;console.log(JSON.stringify(out));
"#,
    );
}

#[test]
fn native_buffer_from_and_copy_bytes_preserve_conversion_bounds_brands_and_hooks() {
    compare_node_stream_source(
        r#"
'use strict';const B=Buffer,out=[],hooks=[];
function check(tag,value,...tail){hooks.length=0;try{const b=B.from(value,...tail);out.push([tag,'ok',Array.from(b),Object.getPrototypeOf(b)===B.prototype,b.buffer===value,hooks.slice()])}catch(e){out.push([tag,e.name,e.code,e.message,hooks.slice()])}}
for(const fn of [B.from,B.copyBytesFrom])out.push(['shape',fn&&fn.name,fn&&fn.length,!!fn&&Object.hasOwn(fn,'prototype')]);
const values=[undefined,null,false,0,1,1n,Symbol('v'),{},Object.create(null),new Boolean(true),new Number(3),new String('test'),{valueOf(){hooks.push('valueOf');return 'test'}},{[Symbol.toPrimitive](hint){hooks.push(hint);return 'test'}},{valueOf(){hooks.push('valueOf');return null}},{valueOf:null},{valueOf:1},{length:3,0:257,1:-1,2:2},{length:'3',0:1},{length:NaN},{type:'Buffer',data:[1,2,3]},new Uint8Array([1,2,255]),new Uint16Array([0xffff,256]),new BigInt64Array([1n]),new DataView(new ArrayBuffer(3)),[1,2,257],['1','2',null]];
for(let i=0;i<values.length;i++)check(['value',i],values[i]);
for(const value of ['test','é','😀','\ud800','aaZZbb'])for(const enc of [undefined,null,false,0,{},'utf8','utf16le','latin1','hex','base64','bogus'])check(['string',value,typeof enc,String(enc)],value,enc);
for(const offset of [undefined,null,0,1,1.5,-1,6,NaN,Infinity,'2',1n,{valueOf(){hooks.push('offset');return 1}}])for(const length of [undefined,null,0,2,2.5,-1,9,NaN,Infinity,'2',1n])check(['ab',typeof offset,String(offset),typeof length,String(length)],new Uint8Array([1,2,3,4,5]).buffer,offset,length);
for(const kind of ['valueOf','primitive','length','buffer','type','data']){
 let o={};
 if(kind==='valueOf')Object.defineProperty(o,'valueOf',{get(){hooks.push('get-valueOf');return function(){hooks.push('call-valueOf');return 'xy'}}});
 if(kind==='primitive')o[Symbol.toPrimitive]=hint=>{hooks.push(hint);return 'xy'};
 if(kind==='length')Object.defineProperty(o,'length',{get(){hooks.push('length');return 2}});
 if(kind==='buffer'){o.buffer=new ArrayBuffer(2)};
 if(kind==='type'){o.type='Buffer';Object.defineProperty(o,'data',{get(){hooks.push('data');return [3,4]}})};
 if(kind==='data')o={type:'Buffer',data:new Uint8Array([3,4])};
 check(['hooks',kind],o);
}
for(const source of [new Uint8Array([1,2,3]),new Uint16Array([0x1234,0xabcd]),new BigInt64Array([1n,-2n]),new DataView(new ArrayBuffer(4)),[],new Uint8Array(0)])for(const offset of [undefined,null,0,1,-1,NaN,1.5,9,'1',1n])for(const length of [undefined,0,1,9,-1]){
 hooks.length=0;try{const b=B.copyBytesFrom(source,offset,length);out.push(['copy',source.constructor.name,typeof offset,String(offset),length,'ok',Array.from(b)])}catch(e){out.push(['copy',source.constructor.name,typeof offset,String(offset),length,e.name,e.code,e.message])}
}
console.log(JSON.stringify(out));
"#,
    );
}

#[test]
fn internal_fast_buffer_shares_public_buffer_identity_and_backing() {
    compare_node_source_with_args(
        r#"
const {FastBuffer}=require('internal/buffer'),stream=require('stream');
const original=Buffer.from([1,2,3,4]),view=new FastBuffer(original.buffer,original.byteOffset,original.byteLength);
console.log(FastBuffer===Buffer[Symbol.species],FastBuffer.prototype===Buffer.prototype,view instanceof Buffer,view.constructor===Buffer,FastBuffer.name,FastBuffer.length);
view[1]=9;console.log(original.toString('hex'),view.readUInt16BE(0));
const raw=new Uint8Array([65,66]),converted=stream._uint8ArrayToBuffer(raw);
console.log(converted instanceof Buffer,Object.getPrototypeOf(converted)===Buffer.prototype,converted.toString(),converted.buffer===raw.buffer);converted[0]=67;console.log(raw[0]);
"#,
        &["--no-warnings", "--expose-internals"],
    );
}

#[test]
fn native_buffer_backing_allocations_preserve_real_alignment_and_snapshots() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-native-buffer-allocation.js"),
        &["--no-warnings", "--expose-internals", "--expose-gc"],
    );
}

#[test]
fn native_buffer_pool_shares_real_aligned_backing_and_preserves_reentrant_copies() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-native-buffer-pool.js"),
        &["--no-warnings", "--experimental-stream-iter"],
    );
}

#[test]
fn native_buffer_unsafe_allocations_preserve_alignment_pooling_snapshots_and_errors() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-native-buffer-unsafe-alignment.js"),
        &["--no-warnings", "--expose-internals", "--expose-gc"],
    );
}

#[test]
fn native_buffer_concat_preserves_pooling_proxy_reads_reentrancy_and_padding() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-native-buffer-concat-pool.js"),
        &[],
    );
}

#[test]
fn native_buffer_latin1_classifies_actual_units_and_preserves_original_validation() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-native-buffer-latin1.js"),
        &["--no-warnings", "--expose-internals"],
    );
}

#[test]
fn native_buffer_public_policy_captures_original_validators_and_coded_constructors() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-native-buffer-policy-captures.js"),
        &["--no-warnings", "--expose-internals"],
    );
}

#[test]
fn buffer_prototype_keys_match_node() {
    // A prototype made before `buffer.js` loads ends with the keys the library gives it, in
    // the library's order and with its attributes, as one the library made itself.
    let directory = buffer_parity_directory();
    let probe = "const p = Object.getPrototypeOf(globalThis.__first());
      console.log(JSON.stringify(Reflect.ownKeys(p).map(k => [String(k), Object.getOwnPropertyDescriptor(p, k)]).map(([k, d]) => [k, 'value' in d, d.enumerable, d.configurable, d.writable])));";
    let eager = directory.path().join("eager.cjs");
    std::fs::write(
        &eager,
        format!("globalThis.__first = () => Buffer.alloc(1);\n{probe}"),
    )
    .unwrap();
    let lazy = directory.path().join("lazy.cjs");
    std::fs::write(&lazy, format!("globalThis.__first = () => require('fs').readFileSync(__dirname + '/small.bin');\n{probe}")).unwrap();
    let eager = run_quench(&eager, &[]);
    assert!(
        eager.contains("readBigUInt64LE") && eager.contains("nodejs.util.inspect.custom"),
        "{eager}"
    );
    assert_eq!(run_quench(&lazy, &[]), eager);
}
