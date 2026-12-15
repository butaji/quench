const assert=require('assert'),{{spawn}}=require('child_process');
const child=spawn(process.execPath,['-e','process.on("message",()=>process.exit(0))'],{{stdio:['ignore','ignore','ignore','ipc']}});
child.unref();
for(const name of ['refCounted','unrefCounted']){{
 const method=child.channel[name],descriptor=Object.getOwnPropertyDescriptor(Object.getPrototypeOf(child.channel),name);
 assert.strictEqual(method.name,name);assert.strictEqual(method.length,0);
 assert.strictEqual(descriptor.enumerable,false);assert.strictEqual(descriptor.writable,true);assert.strictEqual(descriptor.configurable,true);
 assert.throws(()=>method.call({{}}),TypeError);assert.throws(()=>Reflect.construct(method,[]),TypeError);
}}
for(const method of {methods})assert.strictEqual(child.channel[method](),undefined);
console.log('setup');setTimeout(()=>{{console.log('kept');child.send('done')}},50).unref();
