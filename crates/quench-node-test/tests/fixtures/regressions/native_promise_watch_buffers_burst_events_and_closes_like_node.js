const fs=require('fs'),fsp=require('fs/promises'),path=require('path'),os=require('os'),assert=require('assert');
const dir=fs.mkdtempSync(path.join(os.tmpdir(),'quench-pwatch-burst-'));
(async()=>{const watcher=fsp.watch(dir);const next=watcher.next();process.nextTick(()=>{for(const name of ['a','b','c'])fs.writeFileSync(path.join(dir,name),'data');});
const first=await next;assert.strictEqual(first.done,false);assert.strictEqual(Object.getPrototypeOf(first.value),null);const seen=new Set([first.value.filename]);await new Promise(resolve=>setTimeout(resolve,30));
while(seen.size<3){const item=await watcher.next();seen.add(item.value.filename);}assert.deepStrictEqual([...seen].sort(),['a','b','c']);assert.strictEqual((await watcher.return()).done,true);assert.strictEqual((await watcher.next()).done,true);fs.rmSync(dir,{recursive:true,force:true});console.log('buffered');})();
