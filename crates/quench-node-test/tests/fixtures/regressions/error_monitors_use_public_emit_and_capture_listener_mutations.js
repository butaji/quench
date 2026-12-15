// timeout: 5
const assert=require('assert'),{EventEmitter,errorMonitor}=require('events'),result=[];
const emitter=new EventEmitter(),original=emitter.emit,marker=new Error('original');
emitter.emit=function(type,...args){result.push(typeof type);return original.call(this,type,...args)};
emitter.on(errorMonitor,error=>{assert.strictEqual(error,marker);result.push('monitor');emitter.on('error',error=>{assert.strictEqual(error,marker);result.push('handler')})});
assert.strictEqual(emitter.emit('error',marker),true);
let reads=0;const borrowed=Object.create(EventEmitter.prototype),records={error:error=>assert.strictEqual(error,marker)};
Object.defineProperty(borrowed,'_events',{get(){reads++;return records}});
assert.strictEqual(borrowed.emit('error',marker),true);assert.strictEqual(reads,1);
const replaced=new EventEmitter();replaced.on(errorMonitor,()=>{replaced._events={error:()=>{throw 'wrong replacement handler'}}});
assert.throws(()=>replaced.emit('error',marker),error=>error===marker);
console.log(JSON.stringify(result));
