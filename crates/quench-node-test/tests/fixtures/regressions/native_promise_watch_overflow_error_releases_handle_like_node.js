const fs=require('fs'),fsp=require('fs/promises'),path=require('path'),os=require('os'),assert=require('assert');
const dir=fs.mkdtempSync(path.join(os.tmpdir(),'quench-pwatch-overflow-'));
(async()=>{const watcher=fsp.watch(dir,{maxQueue:1,overflow:'error'});const first=watcher.next();process.nextTick(()=>fs.writeFileSync(path.join(dir,'initial'),'data'));await first;
for(const name of ['a','b','c','d'])fs.writeFileSync(path.join(dir,name),'data');await new Promise(resolve=>setTimeout(resolve,50));
await assert.rejects(watcher.next(),error=>{assert.strictEqual(error.code,'ERR_FS_WATCH_QUEUE_OVERFLOW');console.log(error.message);return true;});assert.strictEqual((await watcher.next()).done,true);fs.rmSync(dir,{recursive:true,force:true});console.log('overflow-closed');})();
