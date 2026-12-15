const assert=require('node:assert'),out=[];
for(const value of [true,false,0,-0,NaN,Infinity,42n,'a\ud800b']) {
 const source=Object(value),prototype=Object.getPrototypeOf(source);
 Object.defineProperty(source,'valueOf',{get(){throw 'valueOf hook'}});Object.defineProperty(source,Symbol.toPrimitive,{get(){throw 'primitive hook'}});Object.defineProperty(source,'extra',{enumerable:true,get(){throw 'extra hook'}});
 const [copy,alias]=structuredClone([source,source]);assert.strictEqual(copy,alias);assert.notStrictEqual(copy,source);assert.strictEqual(Object.getPrototypeOf(copy),prototype);assert(Object.is(prototype.valueOf.call(copy),value));assert.strictEqual(Object.hasOwn(copy,'extra'),false);out.push([typeof value,Object.keys(copy)]);
}
for(const Type of [Boolean,Number,String]){const copy=structuredClone(Type.prototype);assert.strictEqual(Object.getPrototypeOf(copy),Type.prototype);assert(Object.is(copy.valueOf(),Type.prototype.valueOf()));}
for(const [value,message] of [[Object(Symbol('x')),'[object Symbol] could not be cloned.'],[Promise.resolve(),'#<Promise> could not be cloned.'],[(function(){return arguments})(1),'#<Object> could not be cloned.']]){Object.defineProperty(value,'extra',{enumerable:true,get(){throw 'rejected getter'}});assert.throws(()=>structuredClone(value),e=>e.name==='DataCloneError'&&e.code===25&&e.message===message);}
const source=Object(12n),original=BigInt;globalThis.BigInt=function(){throw 'replacement'};const copy=structuredClone(source);assert.strictEqual(Object.getPrototypeOf(copy),original.prototype);globalThis.BigInt=original;
console.log(JSON.stringify(out));
