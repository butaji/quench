// timeout: 5
const {getEventListeners}=require('events'),assert=require('assert');
let first,second;try{getEventListeners('INVALID_EMITTER')}catch(error){first=error}try{getEventListeners(42)}catch(error){second=error}
assert(first instanceof TypeError);assert.strictEqual(first.constructor,TypeError);
const prototype=Object.getPrototypeOf(first),symbol=Object.getOwnPropertySymbols(prototype)[0];
const result=[first.name,first.code,first.message,String(first),Reflect.ownKeys(first),
 prototype===Object.getPrototypeOf(second),prototype===TypeError.prototype,
 Reflect.ownKeys(prototype).map(key=>typeof key==='symbol'?key.description:key),
 prototype[symbol],first.toString.name,first.toString.length,Object.hasOwn(first.toString,'prototype')];
for(const name of ['code','message']){const d=Object.getOwnPropertyDescriptor(first,name);result.push([d.writable,d.enumerable,d.configurable])}
first.code='changed';result.push(String(first));
result.push(first.toString.call({name:'Custom',message:'marker',get code(){throw 'code must be captured'}}));
const marker={};assert.throws(()=>first.toString.call({get name(){throw marker}}),error=>error===marker);
console.log(JSON.stringify(result));
