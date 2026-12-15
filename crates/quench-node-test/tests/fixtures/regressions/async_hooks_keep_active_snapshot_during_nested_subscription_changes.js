// timeout: 5
const assert=require('assert'),{createHook,AsyncResource}=require('async_hooks'),result=[];let first,second;
second=createHook({init(id,type){if(['outer','nested','later'].includes(type))result.push('second',type)}});
first=createHook({init(id,type){if(!['outer','nested','later'].includes(type))return;result.push('first',type);if(type==='outer'){first.disable();second.enable();new AsyncResource('nested')}}});
first.enable();new AsyncResource('outer');new AsyncResource('later');second.disable();
const reads=[],marker={};assert.throws(()=>createHook({get init(){reads.push('init');return 1},get before(){reads.push('before');throw marker}}),error=>error===marker);
const sample=createHook({}),prototype=Object.getPrototypeOf(sample),symbol=Object.getOwnPropertySymbols(sample).find(key=>key.description==='init');let copied=0;
Object.defineProperty(prototype,symbol,{configurable:true,set(value){copied++}});
assert.throws(()=>createHook({promiseResolve(){},trackPromises:false}),{code:'ERR_INVALID_ARG_VALUE'});delete prototype[symbol];
console.log(JSON.stringify([result,reads,copied]));
