const assert=require('assert');
const descriptor=Object.getOwnPropertyDescriptor(globalThis,'crypto');
console.log(JSON.stringify([descriptor.enumerable,descriptor.configurable,typeof descriptor.get,descriptor.get.name,descriptor.get.length,descriptor.set]));
const cryptoObject=globalThis.crypto;
assert.strictEqual(cryptoObject,require('crypto').webcrypto);
const values=new Uint8Array(12), slice=values.subarray(3,9);
assert.strictEqual(cryptoObject.getRandomValues(slice),slice);
assert.strictEqual(values[0],0);assert.strictEqual(values[11],0);
for(const value of [new Float32Array(1),new DataView(new ArrayBuffer(1)),new Uint8Array(65537)]) {
  try{cryptoObject.getRandomValues(value);assert.fail('accepted invalid view');}
  catch(error){console.log(error.name);}
}
const method=cryptoObject.getRandomValues;
assert.throws(()=>method(new Uint8Array(1)), {code:'ERR_INVALID_THIS'});
console.log('random-views');
