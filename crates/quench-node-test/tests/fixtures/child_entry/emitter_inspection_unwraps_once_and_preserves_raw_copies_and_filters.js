const EE=require('events');const result=[],emitter=new EE();const symbol=Symbol('event');
const first=()=>{},second=()=>{};
emitter.on('__proto__',first);emitter.on('toString',second);emitter.on(symbol,first);
result.push(emitter.eventNames().map(key=>typeof key==='symbol'?'symbol':key));
emitter.on('event',first);emitter.once('event',first);emitter.once('event',second);
result.push(emitter.listeners('event').map(fn=>fn===first?'first':'second'));
const raw=emitter.rawListeners('event');result.push(raw[0]===first,raw[1]!==first,raw[1].listener===first,raw[2].listener===second);
raw.length=0;result.push(emitter.listenerCount('event'),emitter.listenerCount('event',first),emitter.listenerCount('event',second),emitter.listenerCount('event',null));
emitter.emit('event');result.push(emitter.listenerCount('event'),emitter.listenerCount('event',first));
emitter.removeAllListeners();result.push(emitter.eventNames().length,emitter.listeners(symbol).length);
emitter.on(undefined,first);result.push(emitter.listeners(undefined)[0]===first,emitter.listenerCount(undefined));
let monitors=0;emitter.once(EE.errorMonitor,()=>monitors++);emitter.on('error',()=>{});
emitter.emit('error',new Error('first'));emitter.emit('error',new Error('second'));
result.push(monitors,emitter.listenerCount(EE.errorMonitor));
const listeners=emitter.listeners;emitter.listeners=()=>{throw Error('public override')};
result.push(emitter.listenerCount(undefined),listeners.call(emitter,undefined)[0]===first);
for(const name of ['eventNames','listeners','rawListeners','listenerCount']){
 const fn=EE.prototype[name],descriptor=Object.getOwnPropertyDescriptor(EE.prototype,name);
 result.push([fn.name,fn.length,descriptor.writable,descriptor.enumerable,descriptor.configurable]);
 try{fn.call(null,'event')}catch(error){result.push(error.name)}
}
console.log(JSON.stringify(result));
