const fs=require('fs'),path=require('path'),os=require('os'),assert=require('assert');
for(const file of ['node_modules','node_modules/package.json','a/node_modules','a/node_modules/package.json','src/app.js'])console.log(file,path.matchesGlob(file,'**/node_modules'),path.matchesGlob(file,'**/node_modules/**'));
const dir=fs.mkdtempSync(path.join(os.tmpdir(),'quench-recwatch-glob-'));fs.mkdirSync(path.join(dir,'node_modules'));fs.mkdirSync(path.join(dir,'src'));
const watcher=fs.watch(dir,{recursive:true,ignore:['**/node_modules/**','**/node_modules']});watcher.on('change',(kind,name)=>{assert(!name.includes('node_modules'));if(name==='src/app.js'){assert.strictEqual(kind,'rename');watcher.close();}});
watcher.once('close',()=>{fs.rmSync(dir,{recursive:true,force:true});console.log('globstar');});fs.writeFileSync(path.join(dir,'node_modules','package.json'),'{}');fs.writeFileSync(path.join(dir,'src','app.js'),'code');
