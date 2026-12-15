const assert=require('node:assert'),out=[];
try{structuredClone()}catch(e){out.push([e.name,e.code,e.message]);}
for(const options of ['',1,true,1n,Symbol('x'),{transfer:null},{transfer:''},{transfer:1},{transfer:[1]},{transfer:[null]},{transfer:{[Symbol.iterator]:1}}]){
 try{structuredClone(undefined,options);throw 'accepted invalid options'}catch(e){assert.strictEqual(e.code,'ERR_INVALID_ARG_TYPE');out.push([e.name,e.code,e.message]);}
}
assert.strictEqual(structuredClone(undefined,null),undefined);assert.strictEqual(structuredClone(undefined,{transfer:undefined}),undefined);
const trace=[],buffer=new ArrayBuffer(8),options={get transfer(){trace.push('transfer');return {get [Symbol.iterator](){trace.push('iterator');return function(){trace.push('call');let done=false;return {get next(){trace.push('next');return function(){trace.push('step');if(done)return {done:true};done=true;return {get done(){trace.push('done');return false},get value(){trace.push('value');return buffer}}}}}}}}}};
const copy=structuredClone(buffer,options);assert.strictEqual(copy.byteLength,8);assert.strictEqual(buffer.byteLength,0);out.push(trace);
const marker={};assert.throws(()=>structuredClone({}, {get transfer(){throw marker}}),e=>e===marker);
const original=Array.prototype[Symbol.iterator];Array.prototype[Symbol.iterator]=function(){throw 'public array iterator'};const b=new ArrayBuffer(1);const cloned=structuredClone(b,{transfer:{[Symbol.iterator](){let done=false;return {next(){if(done)return {done:true};done=true;return {value:b,done:false}}}}}});Array.prototype[Symbol.iterator]=original;assert.strictEqual(cloned.byteLength,1);assert.strictEqual(b.byteLength,0);
console.log(JSON.stringify(out));
