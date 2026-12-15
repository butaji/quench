// timeout: 5
const assert=require('assert'),{EventEmitter}=require('events');
const marker=new Error('borrowed');const bare=Object.create(null);
try{EventEmitter.prototype.emit.call(bare,'error',marker);throw 'missing error'}catch(error){assert.strictEqual(error,marker)}
assert.strictEqual(Object.hasOwn(bare,'_events'),false);
assert.strictEqual(EventEmitter.prototype.emit.call({},'unused'),false);
const domain=require('domain'),result=[];
for(const value of [undefined,null,false,0,'',42,'fortytwo',true,marker]){
 const emitter=new EventEmitter(),owner=domain.create();owner.add(emitter);
 owner.on('error',error=>{
  result.push(value?error===value:error instanceof Error);
  if(!value)result.push(error.code,error.message);
  if(error&&typeof error==='object')result.push(error.domain===owner,error.domainEmitter===emitter,error.domainThrown===false,Object.getOwnPropertyDescriptor(error,'domain').enumerable===false);
 });emitter.emit('error',value);
}
console.log(JSON.stringify(result));
