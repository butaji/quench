// flags: --expose-gc
// timeout: 10
const fs=require('fs'),assert=require('assert'),path=require('path'),os=require('os');
const dir=fs.mkdtempSync(path.join(os.tmpdir(),'quench-watch-errors-')),file=path.join(dir,'watched');fs.writeFileSync(file,'before');
const marker={},result=[];
let watcher=fs.watch(file),handle=watcher._handle;
watcher.on('change',()=>{globalThis.gc();throw marker});
process.once('uncaughtException',(reason,origin)=>{
 assert.strictEqual(reason,marker);assert.strictEqual(origin,'uncaughtException');watcher.close();
 result.push(['listener',handle.hasRef()]);
 watcher.on('close',()=>{
  globalThis.gc();const filterMarker={};const filtered=fs.watch(file,{ignore(){globalThis.gc();throw filterMarker}});
  process.once('uncaughtException',(reason,origin)=>{assert.strictEqual(reason,filterMarker);assert.strictEqual(origin,'uncaughtException');filtered.close();filtered.on('close',()=>{fs.rmSync(dir,{recursive:true,force:true});result.push(['filter']);console.log(JSON.stringify(result));});});
  fs.writeFileSync(file,'filter');
 });
});
globalThis.gc();fs.writeFileSync(file,'after');
