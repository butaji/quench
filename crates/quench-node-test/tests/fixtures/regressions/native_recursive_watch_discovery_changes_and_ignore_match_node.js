const fs=require('fs'),path=require('path'),os=require('os'),assert=require('assert');
const dir=fs.mkdtempSync(path.join(os.tmpdir(),'quench-recwatch-events-')),sub=path.join(dir,'sub'),file=path.join(sub,'visible');fs.mkdirSync(sub);fs.writeFileSync(file,'before');
const watcher=fs.watch(dir,{recursive:true,ignore:['*.log',/\.tmp$/]});const result=[];let stage=0;
watcher.on('change',(kind,name)=>{assert(!name.endsWith('.log'));assert(!name.endsWith('.tmp'));if(stage===0&&name==='sub/visible'){assert.strictEqual(kind,'change');stage++;result.push([kind,name]);fs.mkdirSync(path.join(dir,'new'));fs.writeFileSync(path.join(dir,'new','added'),'new');}
else if(stage===1&&name==='new/added'){assert.strictEqual(kind,'rename');stage++;result.push([kind,name]);watcher.close();}});
watcher.once('close',()=>{assert.strictEqual(stage,2);fs.rmSync(dir,{recursive:true,force:true});console.log(JSON.stringify(result));});
fs.writeFileSync(path.join(sub,'ignored.log'),'log');fs.writeFileSync(path.join(sub,'ignored.tmp'),'tmp');fs.writeFileSync(file,'after');
