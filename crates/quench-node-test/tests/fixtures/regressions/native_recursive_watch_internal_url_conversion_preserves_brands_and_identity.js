// flags: --expose-internals
const assert=require('assert'),url=require('url'),internal=require('internal/url');
assert.strictEqual(require('internal/url'),internal);assert.strictEqual(internal.URL,url.URL);assert.strictEqual(internal.fileURLToPath,url.fileURLToPath);assert.strictEqual(Object.hasOwn(url,'toPathIfFileURL'),false);
for(const value of ['.',undefined,null,Buffer.from('path'),{href:'file:///tmp/path'}])assert.strictEqual(internal.toPathIfFileURL(value),value);
assert.strictEqual(internal.toPathIfFileURL(new URL('file:///tmp/a%20b')),'/tmp/a b');
try{internal.toPathIfFileURL(new URL('https://example.com/'));assert.fail('expected error');}catch(error){console.log(error.code);}
console.log('internal-url');
