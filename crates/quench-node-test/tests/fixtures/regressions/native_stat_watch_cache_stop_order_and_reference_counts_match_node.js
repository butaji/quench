const fs=require('fs'),path=require('path'),os=require('os'),assert=require('assert');
const dir=fs.mkdtempSync(path.join(os.tmpdir(),'quench-statwatch-ref-')),file=path.join(dir,'watched');fs.writeFileSync(file,'data');
const a=()=>assert.fail('unchanged file'),b=()=>assert.fail('unchanged file');
const watcher=fs.watchFile(file,{interval:5},a);assert.strictEqual(fs.watchFile(path.join(dir,'.','watched'),{interval:'ignored'},b),watcher);
assert.strictEqual(watcher.unref(),watcher);assert.strictEqual(watcher.unref(),watcher);assert.strictEqual(watcher.ref(),watcher);assert.strictEqual(watcher.ref(),watcher);assert.strictEqual(watcher.ref(),watcher);
fs.unwatchFile(file,()=>{});assert.strictEqual(watcher.listenerCount('change'),2);fs.unwatchFile(file,a);assert.strictEqual(watcher.listenerCount('change'),1);
const result=[];let synchronous=true;watcher.once('stop',()=>{assert(!synchronous);result.push('stop');});watcher.stop();assert.strictEqual(watcher._handle,null);watcher.stop();assert.strictEqual(fs.watchFile(file,b),watcher);fs.unwatchFile(file);synchronous=false;
process.nextTick(()=>{assert.deepStrictEqual(result,['stop']);fs.rmSync(dir,{recursive:true,force:true});console.log(JSON.stringify(result));});
