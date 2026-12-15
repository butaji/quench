// timeout: 5
const assert=require('assert'),hooks=require('async_hooks'),result=[];
const outerId=hooks.executionAsyncId(),outerTrigger=hooks.triggerAsyncId(),outerResource=hooks.executionAsyncResource();let id,resource,hook;
const callbacks={init(value,type,trigger,current){if(type==='probe'){id=value;resource=current;result.push('init',this===hook,trigger,hooks.executionAsyncId()===outerId,hooks.executionAsyncResource()===outerResource)}},before(value){if(value===id)result.push('before',hooks.executionAsyncId()===id,hooks.triggerAsyncId(),hooks.executionAsyncResource()===resource)},after(value){if(value===id)result.push('after',hooks.executionAsyncId()===id)},destroy(value){if(value===id)result.push('destroy')}};
hook=hooks.createHook(callbacks);callbacks.init=()=>{throw 'callback mutation must not replace copied slot'};hook.enable();
const value=new hooks.AsyncResource('probe',{triggerAsyncId:7,requireManualDestroy:true});
assert.strictEqual(value.triggerAsyncId(),7);assert.strictEqual(value.asyncId(),id);
assert.strictEqual(hooks.executionAsyncId(),outerId);assert.strictEqual(hooks.triggerAsyncId(),outerTrigger);
const marker={};assert.throws(()=>value.runInAsyncScope(function(){'use strict';result.push('call',this===undefined);throw marker}),error=>error===marker);
assert.strictEqual(hooks.executionAsyncId(),outerId);assert.strictEqual(hooks.triggerAsyncId(),outerTrigger);
assert.strictEqual(hooks.executionAsyncResource(),outerResource);assert.strictEqual(value.emitDestroy(),value);
Promise.resolve().then(()=>result.push('promise'));
setImmediate(()=>{result.push('immediate');hook.disable();console.log(JSON.stringify(result))});
