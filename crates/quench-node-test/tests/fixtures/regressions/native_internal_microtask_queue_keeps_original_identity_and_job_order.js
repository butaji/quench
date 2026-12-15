// flags: --no-warnings --expose-internals
const original=queueMicrotask;
Object.defineProperty(globalThis,'queueMicrotask',{value(){throw Error('public queue consulted')},writable:false,configurable:false});
const internal=require('internal/process/task_queues');
console.log(internal.queueMicrotask===original,internal.queueMicrotask.name,internal.queueMicrotask.length);
const trace=[];process.nextTick(()=>trace.push('tick'));
internal.queueMicrotask(()=>{trace.push('microtask');console.log(trace.join(','))});trace.push('sync');
