// flags: --no-warnings --expose-internals
// timeout: 10
const {internalBinding}=require('internal/test/binding');const u=internalBinding('util'),c=internalBinding('crypto');
const fs=require('fs'),fc=internalBinding('constants').fs,fd=Object.getOwnPropertyDescriptor(fs,'constants');
console.log(JSON.stringify(['fs-constants',fs.constants===fc,[fd.writable,fd.enumerable,fd.configurable],['UNKNOWN','FILE','DIR','LINK','FIFO','SOCKET','CHAR','BLOCK'].map(k=>[k,Object.getOwnPropertyDescriptor(fc,'UV_DIRENT_'+k)])]));
console.log(JSON.stringify([c.setEngine.name,c.setEngine.length,u.getOwnNonIndexProperties.name,u.getOwnNonIndexProperties.length,u===internalBinding('util'),Object.entries(u.constants)]));
for(const flags of [0,1,65535])console.log(JSON.stringify(['dynamic',flags,c.setEngine('dynamic',flags)]));
const a=[1,2];a.extra=3;Object.defineProperty(a,'hidden',{value:4});a[Symbol('x')]=5;a['01']=6;a['4294967295']=7;
const o={data:1};Object.defineProperties(o,{get:{get(){throw Error('getter invoked')},enumerable:true,configurable:true},set:{set(v){},enumerable:true,configurable:true},both:{get(){throw Error('getter invoked')},set(v){},enumerable:true,configurable:true},fixed:{value:2,enumerable:true}});
for(const object of [a,o,new Uint8Array(3),Object.create(null)])for(const flags of [0,1,2,3,4,8,16,17,31])console.log(JSON.stringify([flags,u.getOwnNonIndexProperties(object,flags).map(k=>typeof k==='symbol'?String(k):k)]));
for(const flags of [0,1,2,3,4,8,16,17,31]){const trace=[];const p=new Proxy({a:1},{ownKeys(){trace.push('keys');return ['a','ghost','0']},getOwnPropertyDescriptor(t,k){trace.push('desc:'+k);return Object.getOwnPropertyDescriptor(t,k)}});console.log(JSON.stringify([flags,u.getOwnNonIndexProperties(p,flags),trace]));}
