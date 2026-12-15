import * as first from {literal};
import assert from 'node:assert/strict';
const base={literal};
const same=await import(base);
assert.strictEqual(first,same);
const relative=await import('./module%20%23%20%C3%BC.mjs');
assert.strictEqual(first,relative);
assert.strictEqual(first,await import(base.replace('file:','FILE:')));
same.increment();assert.strictEqual(first.live,2);
const suffixes=['?x=one','?x=two','?x=/../one','?x=/one','#part','#other','?','#'];
const out=[];
for(const suffix of suffixes){{
 const variant=await import(base+suffix);
 if(suffix==='?'||suffix==='#'){{assert.strictEqual(variant,first);continue;}}
 assert.notStrictEqual(variant,first);
 assert.strictEqual(variant,await import(base+suffix));
 assert.strictEqual(variant.sibling,first.sibling);
 assert.strictEqual(variant.url,base+suffix);
 out.push([suffix,variant.id,variant.live]);
}}
for(const [input,canonical] of [['?x=one#','?x=one'],['?#part','#part']]){{
 assert.strictEqual(await import(base+input),await import(base+canonical));
}}
assert.strictEqual(globalThis.siblingLoads,1);
assert.strictEqual(globalThis.moduleLoads,7);
console.log(JSON.stringify({{out,firstId:first.id,firstLive:first.live}}));
