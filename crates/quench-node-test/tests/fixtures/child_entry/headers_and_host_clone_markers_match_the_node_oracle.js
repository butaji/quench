const {markAsUncloneable}=require('worker_threads');
const globals=['File','FormData','Headers','Request','Response'].map(name=>{const d=Object.getOwnPropertyDescriptor(globalThis,name);return [name,d.writable,d.enumerable,d.configurable,typeof globalThis[name]]});
const h=new Headers([['X-Test',' a '],['x-test','b'],['set-cookie','a=1'],['set-cookie','b=2']]);
const rows=[globals,[...h],h.get('x-test'),h.has('X-Test'),h.getSetCookie()];
h.delete('X-Test'); rows.push(h.has('x-test'));
for (const [name,args] of [['has',[]],['set',['x']],['append',['a b','c']],['append',['x','a\nb']],['get',[Symbol()]]]) {
  try { h[name](...args); } catch(e) { rows.push([e.name,e.message]); }
}
const target=Object.freeze({x:1}); const before=Reflect.ownKeys(target); markAsUncloneable(target); markAsUncloneable(target);
rows.push(JSON.stringify(before)===JSON.stringify(Reflect.ownKeys(target)));
try { structuredClone({target}); } catch(e) { rows.push([e instanceof DOMException,e.name,e.code,e.message]); }
const getterError=new Error('getter'); const input={get x(){throw getterError}};
try {structuredClone(input)} catch(e) {rows.push(e===getterError)}
let saved;try{structuredClone(target)}catch(e){saved=e}
try{structuredClone({get x(){throw saved}})}catch(e){rows.push(e===saved)}
const array=[1,2];markAsUncloneable(array);rows.push(structuredClone(array));
console.log(JSON.stringify(rows));
