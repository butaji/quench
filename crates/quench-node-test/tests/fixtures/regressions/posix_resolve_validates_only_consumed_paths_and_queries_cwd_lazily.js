// timeout: 5
const assert=require('assert'),path=require('path').posix,marker={},result=[];let calls=0;
process.cwd=()=>{calls++;throw marker};
assert.strictEqual(path.resolve('/absolute','leaf'),'/absolute/leaf');
assert.strictEqual(path.resolve({get toString(){throw 'unused path'}},'/absolute','leaf'),'/absolute/leaf');
assert.throws(()=>path.resolve('/absolute',42),{code:'ERR_INVALID_ARG_TYPE'});
assert.strictEqual(calls,0);
for(const args of [[],['.'],[''],['relative']])assert.throws(()=>path.resolve(...args),error=>error===marker);
result.push(calls);process.cwd=()=>{calls++;return '/parent/base'};
result.push(path.resolve('relative'),path.resolve('/root','..','leaf'),calls);
for(const args of [[],['.'],['']]) {let reads=0;process.cwd=()=>++reads===1?'relative':'/second';result.push(path.resolve(...args),reads)}
console.log(JSON.stringify(result));
