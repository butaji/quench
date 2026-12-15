const assert=require('node:assert'),types=require('node:util').types,out=[];
for(const Type of [Error,EvalError,RangeError,ReferenceError,SyntaxError,TypeError,URIError,AggregateError]) {
 const source=Type===AggregateError?new Type([], 'message'):new Type('message');
 source.stack='saved stack';source.extra=42;source.cause=source;
 const copy=structuredClone([source,source]),clone=copy[0];
 assert.strictEqual(clone,copy[1]);assert.strictEqual(clone.cause,clone);assert.notStrictEqual(clone,source);
 assert.strictEqual(Object.getPrototypeOf(clone),Type===AggregateError?Error.prototype:Type.prototype);
 assert.strictEqual(types.isNativeError(clone),true);assert.strictEqual(clone.stack,'saved stack');
 assert.deepStrictEqual(Object.keys(clone),[]);assert.strictEqual(Object.hasOwn(clone,'extra'),false);
 assert.deepStrictEqual(Object.getOwnPropertyDescriptor(clone,'message'),{value:'message',writable:true,enumerable:false,configurable:true});
 const descriptor=Object.getOwnPropertyDescriptor(clone,'cause');assert.strictEqual(descriptor.enumerable,false);assert.strictEqual(descriptor.writable,true);assert.strictEqual(descriptor.configurable,true);
 const stack=Object.getOwnPropertyDescriptor(clone,'stack');out.push([clone.name,typeof stack.get,typeof stack.set,stack.enumerable,stack.configurable]);
 clone.stack='changed';assert.strictEqual(clone.stack,'changed');
}

const unicodeError=new Error();unicodeError.message={toString(){return '\ud800message\udfff'}};unicodeError.stack='fixed';assert.strictEqual(structuredClone(unicodeError).message,'\ud800message\udfff');
const trace=[],oldCause={old:true},source=new Error();
Object.defineProperties(source,{
 message:{configurable:true,value:{toString(){trace.push('message');return 'snapshot message'}}},
 cause:{configurable:true,value:oldCause},
 name:{get(){trace.push('name');Object.defineProperty(source,'message',{value:'mutated'});Object.defineProperty(source,'cause',{value:null});const garbage=[];for(let i=0;i<20000;i++)garbage.push({i});return {toString(){trace.push('name coercion');return 'TypeError'}}}},
 stack:{configurable:true,get(){trace.push('stack');return 'snapshot stack'}}
});
const clone=structuredClone(source);assert.strictEqual(clone.message,'snapshot message');assert.deepStrictEqual(clone.cause,{old:true});assert.notStrictEqual(clone.cause,oldCause);assert.strictEqual(Object.getPrototypeOf(clone),TypeError.prototype);assert.deepStrictEqual(trace,['name','name coercion','message','stack']);out.push(trace);
for(const stack of [undefined,42,null,{}]){const source=new Error();Object.defineProperty(source,'stack',{value:stack});Object.defineProperty(source,'message',{get(){throw 'message accessor'}});Object.defineProperty(source,'cause',{get(){throw 'cause accessor'}});const c=structuredClone(source);assert.strictEqual(Object.hasOwn(c,'message'),false);assert.strictEqual(Object.hasOwn(c,'cause'),false);assert.strictEqual(c.stack,undefined);}
for(const property of ['name','stack']){const marker={};const e=new Error();Object.defineProperty(e,property,{get(){throw marker}});assert.throws(()=>structuredClone(e),e=>e===marker);}
for(const property of ['name','message']){const e=new Error();Object.defineProperty(e,'stack',{value:'fixed'});Object.defineProperty(e,property,{value:Symbol('bad')});assert.throws(()=>structuredClone(e),TypeError);}
const original=TypeError,e=new original('intrinsic');e.stack='fixed';globalThis.TypeError=function(){throw 'replacement'};const c=structuredClone(e);assert.strictEqual(Object.getPrototypeOf(c),original.prototype);globalThis.TypeError=original;
console.log(JSON.stringify(out));
