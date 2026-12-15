const assert=require('assert');
assert.strictEqual(Buffer.alloc.length,3);
for(const value of [Buffer.alloc(5,'ab'),new Buffer.alloc(5,'ab'),Reflect.construct(Buffer.alloc,[5,'ab'],function Other(){})]) {
  assert(Buffer.isBuffer(value));assert.strictEqual(value.toString(),'ababa');
  assert.strictEqual(Object.getPrototypeOf(value),Buffer.prototype);
}
assert.throws(()=>new Buffer.alloc(-1),{code:'ERR_OUT_OF_RANGE'});
console.log('constructible-alloc');
