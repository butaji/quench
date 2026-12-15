// forms: Specialized, Unspecialized, BinaryRoundTrip
var old=Object.getPrototypeOf(globalThis), target=Object.create(old), events=[], receivers=[], gets=0, sets=0, reason={}, throwing=false;
Object.defineProperty(target,'qq_plain',{configurable:true,value:undefined});Object.setPrototypeOf(globalThis,target);
print(qq_plain===undefined);print(typeof qq_plain==='undefined');
var proxy=new Proxy(target,{has(t,k){if(k==='qq_virtual'){events.push('has');$262.gc();return true;}if(k==='qq_absent'){events.push('absent-has');return false;}if(k==='qq_throw' && throwing)throw reason;return Reflect.has(t,k);},get(t,k,r){if(k==='qq_virtual'){events.push('get');receivers.push(r);$262.gc();return undefined;}if(k==='qq_absent'){gets++;return 41;}if(k==='qq_throw')throw reason;return Reflect.get(t,k,r);},set(t,k,v,r){if(k==='qq_virtual'){sets++;receivers.push(r);$262.gc();}return Reflect.set(t,k,v,r);}});
Object.setPrototypeOf(globalThis,proxy);
print(qq_virtual===undefined);print(events.join('|')==='has|get');print(receivers[0]===globalThis);events=[];
print(typeof qq_virtual==='undefined');print(events.join('|')==='has|get');events=[];
for(var i=0;i<2;i++){print(qq_virtual===undefined);}print(events.join('|')==='has|get|has|get');events=[];
try{qq_absent;print(false);}catch(e){print(e instanceof ReferenceError);}print(gets===0);print(typeof qq_absent==='undefined');print(gets===0);
throwing=true;try{qq_throw;print(false);}catch(e){print(e===reason);}try{typeof qq_throw;print(false);}catch(e){print(e===reason);}throwing=false;
Object.defineProperty(target,'qq_throw',{value:17,configurable:true});try{qq_throw;print(false);}catch(e){print(e===reason);}delete target.qq_throw;
(function(){'use strict';qq_virtual=23;})();print(sets===1);print(globalThis.qq_virtual===23);print(receivers[receivers.length-1]===globalThis);delete globalThis.qq_virtual;
(function(){'use strict';qq_virtual={value:43};})();print(sets===2 && globalThis.qq_virtual.value===43);delete globalThis.qq_virtual;
Object.defineProperty(globalThis,'qq_own',{value:undefined,configurable:true});print(qq_own===undefined);print(typeof qq_own==='undefined');delete globalThis.qq_own;
var receiver;target.qq_callable=function(){receiver=this;return 29;};print(qq_callable()===29 && receiver===globalThis);target.qq_callable=function(){'use strict';return this;};print(qq_callable()===undefined);
var count=0, shadowProxy=new Proxy(target,{has(t,k){if(k==='qq_shadow')count++;return Reflect.has(t,k);},get(t,k,r){if(k==='qq_shadow')count++;return Reflect.get(t,k,r);}});Object.setPrototypeOf(globalThis,shadowProxy);
(function(){let qq_shadow=31;print(qq_shadow===31);print(typeof qq_shadow==='number');qq_shadow=37;print(qq_shadow===37);})();print(count===0);
Object.setPrototypeOf(globalThis,target);print(eval('qq_plain')===undefined);print((0,eval)('qq_plain')===undefined);print(Function('return qq_plain')()===undefined);
Object.setPrototypeOf(globalThis,old);try{qq_plain;print(false);}catch(e){print(e instanceof ReferenceError);}print(typeof qq_plain==='undefined');

// repeat: 34 true
