// flags: --no-warnings --expose-internals
const {FastBuffer}=require('internal/buffer'),stream=require('stream');
const original=Buffer.from([1,2,3,4]),view=new FastBuffer(original.buffer,original.byteOffset,original.byteLength);
console.log(FastBuffer===Buffer[Symbol.species],FastBuffer.prototype===Buffer.prototype,view instanceof Buffer,view.constructor===Buffer,FastBuffer.name,FastBuffer.length);
view[1]=9;console.log(original.toString('hex'),view.readUInt16BE(0));
const raw=new Uint8Array([65,66]),converted=stream._uint8ArrayToBuffer(raw);
console.log(converted instanceof Buffer,Object.getPrototypeOf(converted)===Buffer.prototype,converted.toString(),converted.buffer===raw.buffer);converted[0]=67;console.log(raw[0]);
