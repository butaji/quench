'use strict';
const M=require('module'),original=M.prototype.require,out=[];
let calls=0;
M.prototype.require=function(name){if(name==='fs'){calls++;return {calls}}return original.call(this,name)};
Object.defineProperty(globalThis,'fs',{configurable:false});
const a=fs,b=fs;out.push(['blocked-cache',a.calls,b.calls,a===b]);
try{fs=1}catch(e){out.push(['blocked-set',e.name,e.message])}
M.prototype.require=original;
let seen=[];
Object.defineProperty(Object.getPrototypeOf(globalThis),'path',{set(v){seen.push([this===globalThis,v])},configurable:true});
path=4;out.push(['inherited-setter',seen,Object.hasOwn(globalThis,'path')]);
delete Object.getPrototypeOf(globalThis).path;
const marker={};M.prototype.require=function(){throw marker};
try{void vm}catch(e){out.push(['original-error',e===marker])}
M.prototype.require=original;
console.log(JSON.stringify(out));
