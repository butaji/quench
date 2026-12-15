'use strict';const mod=require('buffer'),B=mod.Buffer,u=require('util'),out=[],custom=Symbol.for('nodejs.util.inspect.custom');
for(const key of ['inspect',custom]){const d=Object.getOwnPropertyDescriptor(B.prototype,key);out.push([String(key),d.value.name,d.value.length,Object.hasOwn(d.value,'prototype'),d.writable,d.enumerable,d.configurable])}
{const d=Object.getOwnPropertyDescriptor(mod,'INSPECT_MAX_BYTES');out.push([d.get.name,d.get.length,d.set.name,d.set.length,d.enumerable,d.configurable,B.prototype.inspect===B.prototype[custom]])}
for(const max of [50,2,Infinity,0,2.5,-0]){mod.INSPECT_MAX_BYTES=max;for(const length of [0,2,4,51]){const b=B.alloc(length,'x');out.push([String(max),length,u.inspect(b),b.inspect()]);}}
mod.INSPECT_MAX_BYTES=50;
for(const value of [NaN,-1,'bad',1n,null,{}])try{mod.INSPECT_MAX_BYTES=value;out.push(['set','accepted'])}catch(e){out.push(['set',e.name,e.code,e.message])}
for(const b of [B.alloc(0),B.from([1,2])]){b.extra=new Uint8Array(0);b.inspect=undefined;out.push(['props',u.inspect(b)]);}
const b=B.from([1,2]);Object.defineProperty(b,'constructor',{get(){throw new Error('ignored')}});out.push(['constructor',u.inspect(b)]);

for(const length of [NaN,undefined,-1,-0.5,2.5,100,Infinity])for(const size of [0,4]){const b=B.alloc(size,1),events=[];Object.defineProperty(b,'length',{get(){events.push('length');return length}});try{out.push(['length-hooks',String(length),size,b.inspect(),events])}catch(e){out.push(['length-hooks',String(length),size,e.name,e.code,e.message,events])}}
console.log(JSON.stringify(out));
