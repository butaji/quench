const assert=require('assert'),events=require('events');
const marker={};events.addAbortListener=()=>{throw marker};
const originalPromise=globalThis.Promise,originalApply=Reflect.apply;
globalThis.Promise=function(){throw marker};Reflect.apply=()=>{throw marker};
let descriptor;
try{descriptor=Object.getOwnPropertyDescriptor(events,'on')}finally{globalThis.Promise=originalPromise;Reflect.apply=originalApply}
assert.strictEqual(typeof descriptor.value,'function');assert.strictEqual(descriptor.get,undefined);
assert.strictEqual(descriptor.writable,true);assert.strictEqual(descriptor.enumerable,true);assert.strictEqual(descriptor.configurable,true);
assert.strictEqual(descriptor.value.name,'on');assert.strictEqual(descriptor.value.length,2);
assert.strictEqual(events.on,descriptor.value);Object.freeze(events);assert.strictEqual(events.on,descriptor.value);
(async()=>{
 const controller=new AbortController();controller.signal.addEventListener('abort',event=>event.stopImmediatePropagation());
 const iterator=events.on(new events.EventEmitter(),'data',{signal:controller.signal});
 const pending=iterator.next();controller.abort('reason');
 await assert.rejects(pending,error=>error.code==='ABORT_ERR'&&error.cause==='reason');
 console.log(JSON.stringify({complete:true}));
})().catch(error=>{console.error(error);process.exitCode=1});
