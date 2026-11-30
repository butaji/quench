//! Node child-process conformance tests: buffer mutation.

use super::*;

#[test]
fn typed_array_fill_matches_node_bytes_coercion_and_live_view_ranges() {
    const SOURCE: &str = r#"
const result=[];
for(const Ctor of [Uint8Array,Uint8ClampedArray,Int8Array,Uint16Array,Int16Array,Uint32Array,Int32Array,Float16Array,Float32Array,Float64Array])for(const value of [0,-0,1.5,257,-257,Infinity,NaN]){const whole=new Ctor(5),view=whole.subarray(1,4);const returned=view.fill(value,-2);result.push([Ctor.name,String(value),returned===view,Array.from(new Uint8Array(whole.buffer))]);}
for(const Ctor of [BigInt64Array,BigUint64Array])for(const value of [0n,-1n,(2n**70n)+17n,-(2n**70n)-17n]){const whole=new Ctor(4),view=whole.subarray(1,3);view.fill(value);result.push([Ctor.name,String(value),Array.from(new Uint8Array(whole.buffer))]);}
const trace=[],buffer=new ArrayBuffer(8,{maxByteLength:16}),tracking=new Uint8Array(buffer);tracking.fill({valueOf(){trace.push('value');return 7}},{valueOf(){trace.push('start');buffer.resize(3);return 1}},{valueOf(){trace.push('end');buffer.resize(6);return 5}});result.push(trace,Array.from(tracking));
const fixedBuffer=new ArrayBuffer(8,{maxByteLength:16}),fixed=new Uint8Array(fixedBuffer,2,4);try{fixed.fill(9,{valueOf(){fixedBuffer.resize(3);return 0}})}catch(error){result.push(error.name,fixed.length)}
const shared=new Uint16Array(new SharedArrayBuffer(8));shared.fill(0x4444,1,3);result.push(Array.from(shared));
console.log(JSON.stringify(result));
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
fn native_buffer_backing_getters_preserve_descriptors_membership_and_original_hooks() {
    compare_node_stream_source(
        r#"
"use strict";
const out=[];
for(const key of ['parent','offset']){
 const d=Object.getOwnPropertyDescriptor(Buffer.prototype,key),get=d.get;
 out.push([key,d.enumerable,d.configurable,d.set===undefined,get.name,get.length,Object.hasOwn(get,'prototype')]);
 const b=Buffer.from(new ArrayBuffer(12),3,5);
 out.push(key==='parent'?get.call(b)===b.buffer:get.call(b));
 for(const value of [Buffer.prototype,new Uint8Array(3),new DataView(new ArrayBuffer(4)),{},null,undefined]){try{out.push(get.call(value)===undefined);}catch(e){out.push([e.name,e.message]);}}
 const log=[],marker={};Object.defineProperty(b,key==='parent'?'buffer':'byteOffset',{get(){log.push('get');return marker;}});out.push(get.call(b)===marker,log);
 const fake=Object.create(Buffer.prototype);Object.defineProperty(fake,key==='parent'?'buffer':'byteOffset',{value:marker});out.push(get.call(fake)===marker);
}
const get=Object.getOwnPropertyDescriptor(Buffer.prototype,'parent').get,log=[],marker={},target={buffer:marker};
Object.defineProperty(Buffer,Symbol.hasInstance,{configurable:true,value(value){log.push(this===Buffer,value===target);return true;}});out.push(get.call(target)===marker,log);
Object.defineProperty(Buffer,Symbol.hasInstance,{configurable:true,value(){throw marker;}});try{get.call(target);out.push('accepted');}catch(e){out.push(e===marker);}delete Buffer[Symbol.hasInstance];
console.log(JSON.stringify(out));
"#,
    );
}

#[test]
fn native_buffer_bigint_methods_preserve_layout_original_hooks_errors_and_aliases() {
    compare_node_stream_source(
        r#"
'use strict';
const out=[],names=[];
for(const action of ['read','write'])for(const type of ['BigUInt64','BigInt64'])for(const end of ['LE','BE'])names.push(action+type+end);
function attempt(fn){try{const value=fn();return ['ok',typeof value==='bigint'?value.toString()+'n':value];}catch(e){return [e.name,e.code||null,e.code?e.message:null];}}
for(const name of names){
 const method=Buffer.prototype[name],d=Object.getOwnPropertyDescriptor(Buffer.prototype,name),read=name.startsWith('read');
 out.push([name,method.name,method.length,d.writable,d.enumerable,d.configurable,Object.hasOwn(method,'prototype'),method===Buffer.prototype[name.replace('UInt','Uint')]]);
 for(const offset of [undefined,0,1,-1,.5,NaN,Infinity,'0',null,1n,{}]){
  const b=Buffer.from([128,1,2,3,4,5,6,255,7]);out.push(attempt(()=>read?method.call(b,offset):method.call(b,123456789n,offset)),Array.from(b));
 }
 if(!read)for(const value of [0n,1n,-1n,-(1n<<63n),(1n<<63n)-1n,(1n<<64n)-1n,1n<<64n,123,'bad',true,null,undefined]){const b=Buffer.alloc(8);out.push(attempt(()=>method.call(b,value)),Array.from(b));}
 const log=[],receiver={length:8};for(let i=0;i<8;i++)Object.defineProperty(receiver,i,{get(){log.push(['get',i]);return (i+1)*241;},set(value){log.push(['set',i,value]);}});
 out.push(attempt(()=>read?method.call(receiver):method.call(receiver,name.includes('UInt')?0xfedcba9876543210n:-0x0123456789abcdefn)),log);
 const typed=new Uint8Array(8);out.push(attempt(()=>read?method.call(typed):method.call(typed,42n)),Array.from(typed));
 const base=Buffer.alloc(12),slice=base.subarray(2,10);out.push(attempt(()=>read?method.call(slice):method.call(slice,42n)),Array.from(base));
 const marker={},short={0:1,get length(){throw marker;}};try{read?method.call(short):method.call(short,1n);out.push(false);}catch(e){out.push(e===marker);}
 if(!read){const log=[],b=Buffer.alloc(8),value={[Symbol.toPrimitive](hint){log.push(hint);return 42n;}};out.push(attempt(()=>method.call(b,value)),Array.from(b),log);}
}
for(const name of names.filter(name=>name.startsWith('write'))){
 const log=[],buffer=Buffer.alloc(8);let count=0;const value={[Symbol.toPrimitive](hint){log.push([hint,Array.from(buffer)]);return ++count<4?0x0123456789abcdefn:0xfedcba9876543210n;}};out.push(attempt(()=>Buffer.prototype[name].call(buffer,value)),Array.from(buffer),log);
 const marker={},partial=Buffer.alloc(8);let calls=0;const throwing={[Symbol.toPrimitive](){if(++calls===4)throw marker;return 42n;}};try{Buffer.prototype[name].call(partial,throwing);out.push(false);}catch(error){out.push(error===marker,Array.from(partial));}
}
const original=globalThis.BigInt;globalThis.BigInt=()=>{throw Error('public BigInt must not replace internal conversion');};out.push(Buffer.from([1,0,0,0,0,0,0,0]).readBigUInt64LE().toString());globalThis.BigInt=original;
console.log(JSON.stringify(out));
"#,
    );
}

#[test]
fn native_buffer_swaps_preserve_generic_views_thresholds_aliases_and_backing_identity() {
    compare_node_stream_source(
        r#"
'use strict';
const out=[];
for(const name of ['swap16','swap32','swap64']){
 const d=Object.getOwnPropertyDescriptor(Buffer.prototype,name),method=d.value;
 out.push([name,method.name,method.length,d.writable,d.enumerable,d.configurable,Object.hasOwn(method,'prototype')]);
 for(const length of [0,1,2,4,8,16,24,32,40,48,64,128])for(const Ctor of [Uint8Array,Int8Array,Uint16Array,Uint32Array,BigUint64Array]){
  const view=new Ctor(length);for(let i=0;i<length;i++)view[i]=Ctor===BigUint64Array?BigInt(i+1):(i+1)*257+3;
  try{out.push([Ctor.name,length,method.call(view)===view,Array.from(new Uint8Array(view.buffer))]);}catch(e){out.push([Ctor.name,length,e.name,e.code||null,e.code?e.message:null]);}
 }
 const b=Buffer.from([1,2,3,4,5,6,7,8,9,10]),slice=b.subarray(1,9);try{out.push(method.call(slice)===slice,Array.from(b));}catch(e){out.push(e.name,e.code);}
 for(const value of [{length:8},new DataView(new ArrayBuffer(8)),null,undefined,new Proxy(new Uint8Array(8),{})]){try{method.call(value);out.push('accepted');}catch(e){out.push([e.name,e.code||null]);}}
 const shadow=new Uint8Array(64);for(let i=0;i<shadow.length;i++)shadow[i]=i;Object.defineProperties(shadow,{length:{get(){throw Error('shadow length');}},buffer:{get(){throw Error('shadow buffer');}},byteOffset:{get(){throw Error('shadow offset');}},byteLength:{get(){throw Error('shadow byteLength');}}});try{out.push(method.call(shadow)===shadow,Array.from(shadow));}catch(e){out.push(e.message);}
 const transferred=new Uint8Array(8);structuredClone(transferred.buffer,{transfer:[transferred.buffer]});try{out.push(method.call(transferred)===transferred);}catch(e){out.push([e.name,e.code||null]);}
}
const locale=Object.getOwnPropertyDescriptor(Buffer.prototype,'toLocaleString');out.push(locale.value===Buffer.prototype.toString,locale.enumerable,locale.writable,locale.configurable,Buffer.from('aβ').toLocaleString());
console.log(JSON.stringify(out));
"#,
    );
}

#[test]
fn native_buffer_fill_preserves_overloads_views_ranges_coercions_and_overlap() {
    compare_node_stream_source(
        r#"
'use strict';const B=require('buffer').Buffer,out=[],fn=B.prototype.fill,d=Object.getOwnPropertyDescriptor(B.prototype,'fill');out.push([fn.name,fn.length,Object.hasOwn(fn,'prototype'),d.writable,d.enumerable,d.configurable]);
const values=[undefined,null,true,false,0,-1,257,NaN,Infinity,1n,Symbol('v'),'', 'a','é','😀','yKJh','\u0222',B.from([1,2]),new Uint8Array([3,4]),new Uint16Array([0x1234,0x5678]),new DataView(new ArrayBuffer(2)),new ArrayBuffer(2),[],{}, {valueOf(){return 7}}];
for(let i=0;i<values.length;i++)for(const tail of [[],[1,4],[1,4,'utf8'],['hex'],['base64'],[0,0,'bogus'],[9,10]]){const b=B.alloc(8,0x7f);try{out.push([i,tail,fn.call(b,values[i],...tail)===b,Array.from(b)])}catch(e){out.push([i,tail,e.name,e.code,e.message,Array.from(b)])}}
for(const name of ['offset','end','encoding'])for(const value of [null,'2',NaN,1.1,-1,9,Infinity,1n,{},true]){const b=B.alloc(8,0x7f),args=name==='offset'?['ab',value,4]:name==='end'?['ab',1,value]:['ab',1,4,value];try{out.push([name,typeof value,String(value),fn.apply(b,args)===b,Array.from(b)])}catch(e){out.push([name,typeof value,String(value),e.name,e.code,e.message])}}
for(const receiver of [new Uint8Array(8),new Uint16Array(4),{},null])try{out.push(['receiver',fn.call(receiver,'ab',1,3)===receiver,Array.from(receiver)])}catch(e){out.push(['receiver',e.name,e.code,e.message])}
const b=B.from([1,2,3,4,5,6,7,8]);out.push(['overlap',fn.call(b,b.subarray(0,3),1,8)===b,Array.from(b)]);

for(const value of [B.alloc(0),new Uint8Array(0),new DataView(new ArrayBuffer(0)),new DataView(new Uint8Array([3,4]).buffer),new Uint8Array([5,6]).buffer,new String('7')]){const b=B.alloc(8,0x7f);try{out.push(['additional-value',Object.prototype.toString.call(value),fn.call(b,value)===b,Array.from(b)])}catch(e){out.push(['additional-value',Object.prototype.toString.call(value),e.name,e.code,e.message,Array.from(b)])}}
for(const length of [2,4,9]){const events=[],encoding={length,toString(){events.push('string');return 'utf8'}};const b=B.alloc(8);try{out.push(['encoding-hooks',length,fn.call(b,'ab',1,4,encoding)===b,events,Array.from(b)])}catch(e){out.push(['encoding-hooks',length,e.name,e.code,e.message,events])}}
console.log(JSON.stringify(out));
"#,
    );
}

#[test]
fn native_buffer_binding_fill_preserves_statuses_indices_and_shared_byte_policy() {
    compare_node_stream_source(
        r#"
'use strict';
const {spawnSync}=require('child_process');
const source=`process.emitWarning=()=>{};const internal=require('internal/test/binding').internalBinding,binding=internal('buffer'),f=binding.fill,out=[];out.push(binding===internal('buffer'));out.push([f.name,f.length,Object.hasOwn(f,'prototype')]);for(const args of [[1,-1,0,1],[1,0,-2,1],[1,0,3,1],['ab',0,4,'utf8'],['x',0,4,'hex'],[Buffer.alloc(0),0,4,'utf8'],[true,1,4,'utf8'],[new Uint8Array([2,3]),1,7,'utf8']]){const b=Buffer.alloc(8,0x7f);try{const value=f(b,...args);out.push([value===undefined?'undefined':value,Array.from(b)])}catch(e){out.push([e.name,e.code,e.message,Array.from(b)])}}console.log(JSON.stringify(out));`;
const result=spawnSync(process.execPath,['--expose-internals','-e',source],{encoding:'utf8'});console.log(JSON.stringify([result.status,result.signal,result.stdout,result.stderr]));
"#,
    );
}

#[test]
fn native_buffer_inspection_preserves_aliases_limits_properties_and_constructor_errors() {
    compare_node_stream_source(
        r#"
'use strict';const mod=require('buffer'),B=mod.Buffer,u=require('util'),out=[],custom=Symbol.for('nodejs.util.inspect.custom');
for(const key of ['inspect',custom]){const d=Object.getOwnPropertyDescriptor(B.prototype,key);out.push([String(key),d.value.name,d.value.length,Object.hasOwn(d.value,'prototype'),d.writable,d.enumerable,d.configurable])}
{const d=Object.getOwnPropertyDescriptor(mod,'INSPECT_MAX_BYTES');out.push([d.get.name,d.get.length,d.set.name,d.set.length,d.enumerable,d.configurable,B.prototype.inspect===B.prototype[custom]])}
for(const max of [50,2,Infinity,0,2.5,-0]){mod.INSPECT_MAX_BYTES=max;for(const length of [0,2,4,51]){const b=B.alloc(length,'x');out.push([String(max),length,u.inspect(b),b.inspect()]);}}
mod.INSPECT_MAX_BYTES=50;
for(const value of [NaN,-1,'bad',1n,null,{}])try{mod.INSPECT_MAX_BYTES=value;out.push(['set','accepted'])}catch(e){out.push(['set',e.name,e.code,e.message])}
for(const b of [B.alloc(0),B.from([1,2])]){b.extra=new Uint8Array(0);b.inspect=undefined;out.push(['props',u.inspect(b)]);}
const b=B.from([1,2]);Object.defineProperty(b,'constructor',{get(){throw new Error('ignored')}});out.push(['constructor',u.inspect(b)]);

for(const length of [NaN,undefined,-1,-0.5,2.5,100,Infinity])for(const size of [0,4]){const b=B.alloc(size,1),events=[];Object.defineProperty(b,'length',{get(){events.push('length');return length}});try{out.push(['length-hooks',String(length),size,b.inspect(),events])}catch(e){out.push(['length-hooks',String(length),size,e.name,e.code,e.message,events])}}
console.log(JSON.stringify(out));
"#,
    );
}

#[test]
fn native_binary_inspection_preserves_view_layouts_backing_and_detached_state() {
    compare_node_stream_source(
        r#"
'use strict';const u=require('util'),out=[];
for(const value of [new Uint8Array(0),new Uint8Array([1,2,255]),new Uint16Array([256,512]),new BigInt64Array([-1n,2n]),new ArrayBuffer(0),new Uint8Array([1,2,3]).buffer,new DataView(new ArrayBuffer(0)),new DataView(new Uint8Array([3,4]).buffer)])out.push(u.inspect(value));
const ab=new ArrayBuffer(2);structuredClone(ab,{transfer:[ab]});out.push(u.inspect(ab));
console.log(JSON.stringify(out));
"#,
    );
}

#[test]
fn native_buffer_static_comparison_preserves_brands_detachment_metadata_and_byte_order() {
    compare_node_stream_source(
        r#"
const B=Buffer,out=[];const f=B.compare,d=Object.getOwnPropertyDescriptor(B,'compare');out.push([f.name,f.length,Object.hasOwn(f,'prototype'),d.writable,d.enumerable,d.configurable]);function record(a,b){try{out.push(['ok',f(a,b)])}catch(e){out.push([e.name,e.code,e.message])}};const fake=Object.create(B.prototype),u8=new Uint8Array([1,2]);for(const a of [undefined,null,0,'x',{},fake,new Uint8ClampedArray([1]),new Uint16Array([1]),new DataView(new ArrayBuffer(1)),B.from([]),B.from([1]),u8])for(const b of [undefined,fake,new Uint8Array([]),new Uint8Array([1,3]),u8])record(a,b);const ab=new ArrayBuffer(2),view=new Uint8Array(ab);structuredClone(ab,{transfer:[ab]});record(view,view);record(view,B.alloc(0));for(const left of [{},fake,new Uint8Array([1,2]),new Uint16Array([513]),B.alloc(0)])for(const right of [undefined,fake,new Uint8Array([]),new Uint8Array([1,2])]){try{out.push(['equals','ok',B.prototype.equals.call(left,right)])}catch(e){out.push(['equals',e.name,e.code,e.message])}};const eq=B.prototype.equals;out.push(['equals-shape',eq.name,eq.length,Object.hasOwn(eq,'prototype')]);console.log(JSON.stringify(out));
"#,
    );
}

#[test]
fn typed_array_base_method_receiver_failures_match_node() {
    compare_node_stream_source(
        r#"
const out=[],assert=require('node:assert');
for(const name of ['includes','indexOf','join','reverse','fill','copyWithin','slice','keys','values','entries']){
 for(const kind of ['brand','detached','out-of-bounds']){
  let value={toString(){throw Error('public conversion')}};
  if(kind!=='brand'){const b=new ArrayBuffer(8,{maxByteLength:16});value=new Uint8Array(b,4,2);if(kind==='detached')b.transfer();else b.resize(2);}
  let called=false;const arg={valueOf(){called=true;throw Error('converted argument')},toString(){called=true;throw Error('converted argument')}};
  assert.throws(()=>Uint8Array.prototype[name].call(value,arg),e=>{out.push([name,kind,e.name,e.message,e.code??null]);return e instanceof TypeError});assert.strictEqual(called,false);
 }
}
console.log(JSON.stringify(out));
"#,
    );
}
