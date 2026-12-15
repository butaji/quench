// timeout: 10
const fs=require('fs'),cp=require('child_process'),path=require('path'),os=require('os'),assert=require('assert'),result=[];
try{fs.watch('quench-watch-definitely-missing');assert.fail('expected error')}catch(error){result.push([error.message,error.errno,error.code,error.syscall,error.path,error.filename,Object.keys(error)]);}
const dormant=fs.watch('quench-watch-definitely-missing',{throwIfNoEntry:false});assert.strictEqual(dormant._handle.initialized,false);assert.strictEqual(dormant.close(),undefined);assert(dormant._handle);dormant.unref();
const dir=fs.mkdtempSync(path.join(os.tmpdir(),'quench-watch-exit-')),file=path.join(dir,'watched');fs.writeFileSync(file,'data');
for(const action of ['options','unref','restore']){
 const source='const fs=require("fs");const watcher=fs.watch('+JSON.stringify(file)+','+(action==='options'?'{persistent:false}':'{}')+');'+(action==='options'?'':'watcher.unref();')+(action==='restore'?'watcher.ref();':'')+'console.log("ready");';
 const child=cp.spawnSync(process.execPath,['-e',source],{encoding:'utf8',timeout:1000});assert.strictEqual(child.stdout,'ready\n');
 if(action==='restore'){assert.strictEqual(child.error.code,'ETIMEDOUT');result.push([action,child.error.code]);}else{assert.strictEqual(child.status,0);assert.strictEqual(child.error,undefined);result.push([action,child.status]);}
}
fs.rmSync(dir,{recursive:true,force:true});console.log(JSON.stringify(result));
