// flags: --expose-gc
const fs=require('fs'),path=require('path'),os=require('os'),assert=require('assert');
const dir=fs.mkdtempSync(path.join(os.tmpdir(),'quench-statwatch-bigint-')),file=path.join(dir,'watched'),result=[];let phase=0;const marker={original:true};
const watcher=fs.watchFile(file,{interval:1,bigint:true},(current,previous)=>{
 global.gc();assert.strictEqual(typeof current.ino,'bigint');assert.strictEqual(typeof previous.ino,'bigint');
 for(const key of ['atime','mtime','ctime','birthtime'])assert.strictEqual(current[key+'Ns']/1000000n,current[key+'Ms']);
 if(phase++===0){assert.strictEqual(current.ino,0n);assert.strictEqual(current.atime.getTime(),0);result.push('missing');fs.writeFileSync(file,'abc');fs.utimesSync(file,1.234567,1.234567);}
 else {assert(current.ino>0n);assert.strictEqual(current.size,3n);assert(current.isFile());assert(current.ctimeNs>9007199254740991n);assert.strictEqual(current.atime.getTime(),1234);result.push('created');fs.unwatchFile(file);throw marker;}
});
process.once('uncaughtException',error=>{assert.strictEqual(error,marker);result.push('original');});
watcher.once('stop',()=>{global.gc();fs.rmSync(dir,{recursive:true,force:true});result.push('stop');console.log(JSON.stringify(result));});global.gc();
