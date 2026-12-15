const assert=require('assert'),events=require('events');Object.freeze(events);
const descriptor=Object.getOwnPropertyDescriptor(events,'on');assert.strictEqual(typeof descriptor.value,'function');
assert.strictEqual(descriptor.writable,false);assert.strictEqual(descriptor.configurable,false);assert.strictEqual(descriptor.enumerable,true);
assert.strictEqual(events.on,descriptor.value);
(async()=>{const emitter=new events.EventEmitter(),iterator=events.on(emitter,'data');emitter.emit('data',42);assert.deepStrictEqual((await iterator.next()).value,[42]);await iterator.return();console.log(JSON.stringify({complete:true}));})().catch(error=>{console.error(error);process.exitCode=1});
