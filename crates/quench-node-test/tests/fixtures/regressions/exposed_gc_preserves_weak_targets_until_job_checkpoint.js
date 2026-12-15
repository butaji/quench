// flags: --expose-gc
// timeout: 5
const descriptor=Object.getOwnPropertyDescriptor(globalThis,'gc');
console.log('gc',gc.name,gc.length,descriptor.writable,descriptor.enumerable,descriptor.configurable,'prototype' in gc);
const first=new WeakRef({});
gc(); console.log('sync',first.deref()!==undefined);
process.nextTick(()=>{gc();console.log('tick',first.deref()!==undefined)});
Promise.resolve().then(()=>{gc();console.log('promise',first.deref()!==undefined)});
setTimeout(()=>{gc();console.log('timer',first.deref()===undefined);
 const target=new WeakRef({});gc();console.log('new',target.deref()!==undefined);
 setTimeout(()=>{const value=target.deref();gc();console.log('deref',value===undefined||target.deref()===value)},0);
},10);
