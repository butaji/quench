// timeout: 5
const assert=require('assert'),events=require('events'),hooks=require('async_hooks'),result=[];
const E=events.EventEmitterAsyncResource;assert.strictEqual(E,events.EventEmitterAsyncResource);
const descriptor=Object.getOwnPropertyDescriptor(events,'EventEmitterAsyncResource');
result.push(E.name,E.length,descriptor.enumerable,descriptor.configurable,descriptor.get.name);
let id,resource,owner;const outer=hooks.executionAsyncId();const hook=hooks.createHook({init(value,type,trigger,current){if(type==='Foo'){id=value;resource=current;result.push('init',trigger===outer);assert.throws(()=>current.eventEmitter,/Cannot read private member/)}},before(value){if(value===id)result.push('before')},after(value){if(value===id)result.push('after')},destroy(value){if(value===id)result.push('destroy')}}).enable();
class Foo extends E {}owner=new Foo();assert.strictEqual(owner.asyncId,id);assert.strictEqual(owner.triggerAsyncId,outer);assert.strictEqual(owner.asyncResource,resource);assert.strictEqual(resource.eventEmitter,owner);
owner.on('value',function(a,b){result.push('listener',this===owner,hooks.executionAsyncId()===id,hooks.executionAsyncResource()===resource,a,b)});
assert.strictEqual(owner.emit('value',1,2),true);assert.strictEqual(hooks.executionAsyncId(),outer);assert.strictEqual(owner.emitDestroy(),undefined);
assert.throws(()=>E.prototype.emit('value'),/Cannot read private member/);assert.throws(()=>E.prototype.emitDestroy(),/Cannot read private member/);
for(const name of ['asyncId','triggerAsyncId','asyncResource'])assert.throws(()=>Reflect.get(E.prototype,name,{}),/Cannot read private member/);
assert.throws(()=>new E(),{code:'ERR_INVALID_ARG_TYPE'});assert.throws(()=>new E({name:42}),{code:'ERR_INVALID_ARG_TYPE'});
let reads=0;const named=new E({get name(){reads++;return 'Named'},triggerAsyncId:7});assert.strictEqual(named.triggerAsyncId,7);result.push(reads,named.asyncResource.eventEmitter===named);
setImmediate(()=>{hook.disable();console.log(JSON.stringify(result))});
