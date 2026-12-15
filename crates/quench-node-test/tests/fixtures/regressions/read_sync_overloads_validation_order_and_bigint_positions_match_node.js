const fs=require('node:fs'),os=require('node:os'),path=require('node:path'),assert=require('node:assert'),out=[];
const directory=fs.mkdtempSync(path.join(os.tmpdir(),'quench-read-policy-')),file=path.join(directory,'file');fs.writeFileSync(file,'abcdef');
function capture(args){try{return ['value',fs.readSync(...args)]}catch(e){return ['error',e.name,e.code??null,e.message,Reflect.ownKeys(e).filter(k=>k!=='stack').map(String),Reflect.ownKeys(Object.getPrototypeOf(e)).map(String)]}}
try {
 for(const fd of [-1,999999,{},'1',null,1.5])for(const buffer of [{},Buffer.alloc(1)])for(const length of [0,1,undefined])out.push(capture([fd,buffer,0,length,0]));
 for(const offset of [undefined,null,0,-1,1.5,'0',{},[],()=>0])out.push(capture([-1,Buffer.alloc(2),offset]));
 for(const length of [undefined,null,0,-1,1.5,'1',NaN,Infinity,2**32,2**32+1,1n,Symbol('length')])out.push(capture([-1,Buffer.alloc(2),0,length,0]));
 for(const position of [undefined,null,-1,0,-2,1.5,'0',0n,-1n,3n,2n**63n-1n,2n**63n]){
  const fd=fs.openSync(file,'r'),buffer=Buffer.alloc(2);try{out.push([capture([fd,buffer,0,2,position]),Array.from(buffer),fs.readFileSync(fd,'utf8')])}finally{fs.closeSync(fd)}
 }
 const trace=[],marker={};let buffer=Buffer.alloc(2);
 let options={get offset(){trace.push('offset');return -1},get length(){trace.push('length');throw marker},get position(){trace.push('position');return 0}};
 assert.throws(()=>fs.readSync(-1,buffer,options),e=>e===marker);out.push(trace.splice(0));
 options={get offset(){trace.push('offset');return 0},get length(){trace.push('length');return {valueOf(){trace.push('coerce length');return 0}}},get position(){trace.push('position');return null}};
 out.push(capture([{},buffer,options]),trace.splice(0));
 for(const name of ['byteLength'])Object.defineProperty(buffer,name,{get(){trace.push(name);return 2}});
 out.push(capture([-1,buffer,{offset:0,length:0}]),trace.splice(0));
 out.push(capture([-1,buffer,{offset:0,length:1}]),trace.splice(0));
}finally{fs.rmSync(directory,{recursive:true,force:true})}
console.log(JSON.stringify(out));
