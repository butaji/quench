// flags: --expose-gc
// timeout: 10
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
