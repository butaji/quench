const assert=require('node:assert'),out=[];
for(const name of ['encodeURI','encodeURIComponent'])for(const value of ['\ud800','\udfff','a\ud800b'])assert.throws(()=>globalThis[name](value),e=>{out.push([name,e.name,e.message,e.code??null]);return e instanceof URIError&&e.message==='URI malformed'});
for(const name of ['decodeURI','decodeURIComponent'])for(const value of ['%','%0','%ZZ','%FF','%C0%80','%ED%A0%80','%F4%90%80%80','%E2%82','%E2x%82%AC'])assert.throws(()=>globalThis[name](value),e=>{out.push([name,e.name,e.message,e.code??null]);return e instanceof URIError&&e.message==='URI malformed'});
assert.strictEqual(decodeURIComponent('\ud800'),'\ud800');assert.strictEqual(decodeURIComponent('%F0%90%80%80'),'𐀀');assert.strictEqual(decodeURI('%2f'),'%2f');assert.strictEqual(decodeURIComponent('%2f'),'/');
console.log(JSON.stringify(out));
