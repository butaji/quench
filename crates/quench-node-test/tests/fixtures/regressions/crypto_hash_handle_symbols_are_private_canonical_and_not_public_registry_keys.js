// flags: --expose-internals
const assert=require('node:assert'),crypto=require('node:crypto'),utility=require('internal/crypto/util'),key=utility.kHandle;
assert.strictEqual(key.description,'kHandle');assert.strictEqual(Symbol.keyFor(key),undefined);
const first=crypto.createHash('sha256');assert(Object.getOwnPropertySymbols(first).includes(key));
const replacement=Symbol('replacement');utility.kHandle=replacement;
try {
 const second=crypto.createHash('sha256');assert(Object.getOwnPropertySymbols(second).includes(key));assert(!Object.getOwnPropertySymbols(second).includes(replacement));
 assert.strictEqual(first.update('abc').digest('hex'),second.update('abc').digest('hex'));
 console.log(key.description,Symbol.keyFor(key)===undefined,first instanceof crypto.Hash);
}finally{utility.kHandle=key;}
