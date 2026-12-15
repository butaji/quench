// timeout: 5
const assert=require('assert'),{EventEmitter,getEventListeners}=require('events');
function a(){}function b(){}
for(const target of [new EventEmitter(),new EventTarget()]){
 const add=target.on||target.addEventListener,remove=target.off||target.removeEventListener;
 add.call(target,'x',a);add.call(target,'x',b);
 const snapshot=getEventListeners(target,'x');assert.deepStrictEqual(snapshot,[a,b]);
 snapshot.length=0;assert.deepStrictEqual(getEventListeners(target,'x'),[a,b]);
 remove.call(target,'x',a);assert.deepStrictEqual(getEventListeners(target,'x'),[b]);
 assert.deepStrictEqual(getEventListeners(target,'absent'),[]);
}
const calls=[],original={get listeners(){calls.push('get');return function(type){calls.push(this===original,type);return 42}}};
assert.strictEqual(getEventListeners(original,'custom'),42);
console.log(JSON.stringify([getEventListeners.name,getEventListeners.length,calls]));
