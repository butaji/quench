// flags: --expose-internals --no-warnings
const types=require('util/types'),internal=require('internal/util/types'),raw=require('internal/test/binding').internalBinding('types');
const out=[types===internal,types===require('util').types,Object.keys(raw),Object.entries(types).map(([key,value])=>[key,value.name,value.length,Function.prototype.toString.call(value),Object.hasOwn(value,'prototype'),Object.getOwnPropertyDescriptor(types,key)])];
out.push(Object.keys(raw).every(key=>raw[key]===types[key]),types.isArrayBufferView===ArrayBuffer.isView);
console.log(JSON.stringify(out));
