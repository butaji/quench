const fs=require('node:fs'),os=require('node:os'),path=require('node:path'),assert=require('node:assert');
const directory=fs.mkdtempSync(path.join(os.tmpdir(),'quench-read-copy-')),file=path.join(directory,'file'),output=[];
fs.writeFileSync(file,'abcdef');
try {
 for (const kind of ['Uint8Array','Uint16Array','Int32Array','Float64Array','BigInt64Array','DataView']) {
  const backing=new ArrayBuffer(32),view=kind==='DataView'?new DataView(backing,8,16):new globalThis[kind](backing,8,16/globalThis[kind].BYTES_PER_ELEMENT);
  for(const name of ['buffer','byteOffset','set']) Object.defineProperty(view,name,{get(){throw new Error('public '+name)}});
  const fd=fs.openSync(file,'r');try {
   const count=fs.readSync(fd,view,2,4,0);assert.strictEqual(count,4);output.push([kind,Array.from(new Uint8Array(backing)),fs.readSync(fd,view,0,2,6)]);
  }finally{fs.closeSync(fd)}
 }
 const fd=fs.openSync(file,'r'),buffer=Buffer.alloc(8);try {
  Object.defineProperty(buffer,'set',{value(){throw new Error('public Buffer.set')}});
  output.push(['buffer',fs.readSync(fd,buffer,1,6,0),Array.from(buffer)]);
 }finally{fs.closeSync(fd)}
}finally{fs.rmSync(directory,{recursive:true,force:true})}
console.log(JSON.stringify(output));
