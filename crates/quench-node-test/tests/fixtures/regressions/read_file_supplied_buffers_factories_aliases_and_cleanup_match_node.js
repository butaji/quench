const fs=require('node:fs'),os=require('node:os'),path=require('node:path'),assert=require('node:assert'),out=[];
const dir=fs.mkdtempSync(path.join(os.tmpdir(),'quench-read-buffers-')),file=path.join(dir,'file'),empty=path.join(dir,'empty');
fs.writeFileSync(file,'abcdef');fs.writeFileSync(empty,'');
function capture(operation){try{const value=operation();return ['value',Buffer.isBuffer(value),typeof value==='string'?value:Array.from(value)]}catch(e){return ['error',e.name,e.code??null,e.syscall??null,e.message]}}
try{
 for(const kind of ['Buffer','Uint8Array','Uint16Array','DataView']){
  const backing=new ArrayBuffer(20),view=kind==='Buffer'?Buffer.from(backing,2,12):kind==='Uint8Array'?new Uint8Array(backing,2,12):kind==='Uint16Array'?new Uint16Array(backing,2,6):new DataView(backing,2,12);
  const result=fs.readFileSync(file,{buffer:view});assert(Buffer.isBuffer(result));assert.strictEqual(result.buffer,backing);assert.strictEqual(result.byteOffset,2);assert.strictEqual(result.length,6);assert.strictEqual(result.toString(),'abcdef');out.push([kind,Array.from(new Uint8Array(backing)),result.length]);
 }
 const options={buffer(size){assert.strictEqual(this,options);out.push(['factory',size]);fs.writeFileSync(file,'UVWXYZmore');return new Uint8Array(12)}};out.push(capture(()=>fs.readFileSync(file,options)));fs.writeFileSync(file,'abcdef');
 for(const buffer of [Buffer.alloc(3),new Uint8Array(3),()=>Buffer.alloc(3),()=>null,()=>({}),()=>{throw 'factory-marker'}])out.push(capture(()=>fs.readFileSync(file,{buffer})));
 for(const size of [0,2])out.push(capture(()=>fs.readFileSync(empty,{buffer:Buffer.alloc(size)})));
 out.push(capture(()=>fs.readFileSync(file,{encoding:'utf8',buffer:Buffer.alloc(8)})));
 const originalOpen=fs.openSync,originalRead=fs.readSync,originalClose=fs.closeSync,trace=[];let opened;
 try{
  fs.openSync=function(...args){trace.push('open');opened=Reflect.apply(originalOpen,this,args);return opened};
  fs.readSync=function(...args){trace.push('read');return Reflect.apply(originalRead,this,args)};
  fs.closeSync=function(...args){trace.push('close');return Reflect.apply(originalClose,this,args)};
  out.push(capture(()=>fs.readFileSync(file,{buffer(size){trace.push('factory:'+size);return Buffer.alloc(8)}})));assert.throws(()=>fs.fstatSync(opened),e=>e.code==='EBADF');out.push(trace.splice(0));
  const marker={};assert.throws(()=>fs.readFileSync(file,{buffer(){throw marker}}),e=>e===marker);assert.throws(()=>fs.fstatSync(opened),e=>e.code==='EBADF');out.push(trace.splice(0));
 }finally{fs.openSync=originalOpen;fs.readSync=originalRead;fs.closeSync=originalClose;}
 const fd=fs.openSync(file,'r');try{const marker={};assert.throws(()=>fs.readFileSync(fd,{buffer(){throw marker}}),e=>e===marker);assert.strictEqual(fs.fstatSync(fd).size,6);out.push(capture(()=>fs.readFileSync(fd,{buffer:Buffer.alloc(8)})));}finally{fs.closeSync(fd);}
 out.push(capture(()=>fs.readFileSync(dir,{buffer:Buffer.alloc(8)})));
}finally{fs.rmSync(dir,{recursive:true,force:true});}
console.log(JSON.stringify(out));
