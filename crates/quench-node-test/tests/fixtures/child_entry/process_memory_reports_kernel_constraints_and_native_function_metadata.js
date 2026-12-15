const fs=require('node:fs'),os=require('node:os'),assert=require('node:assert'),processModule=require('node:process'),out=[];
const physical=os.totalmem();
for(const name of ['availableMemory','constrainedMemory']){
 const fn=processModule[name],descriptor=Object.getOwnPropertyDescriptor(processModule,name);
 out.push([name,fn.name,fn.length,Object.getOwnPropertyNames(fn),descriptor.writable,descriptor.enumerable,descriptor.configurable]);
 const value=Reflect.apply(fn,{unrelated:true},[{valueOf(){throw Error('argument coercion')}}]);
 assert(Number.isFinite(value)&&value>=0);
 if(name==='availableMemory')assert(value<=physical);
 else out.push(['constraint',value]);
 assert.throws(()=>Reflect.construct(fn,[]),TypeError);
}
const original=fs.readFileSync;fs.readFileSync=()=>{throw Error('public fs hook')};
try{assert.strictEqual(typeof processModule.availableMemory(),'number');assert.strictEqual(typeof processModule.constrainedMemory(),'number');out.push('native facts')}finally{fs.readFileSync=original}
console.log(JSON.stringify(out));
