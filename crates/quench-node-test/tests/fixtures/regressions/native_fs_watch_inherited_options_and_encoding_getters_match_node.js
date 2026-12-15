// timeout: 10
const fs=require('fs'),assert=require('assert'),path=require('path'),os=require('os'),result=[];
const dir=fs.mkdtempSync(path.join(os.tmpdir(),'quench-watch-options-')),file=path.join(dir,'watched');fs.writeFileSync(file,'data');
for(const encoding of ['utf8','buffer']){
 const trace=[],proto={get encoding(){trace.push('encoding');return encoding},get signal(){trace.push('signal');return undefined},persistent:false};
 const options=Object.create(proto);const marker={};Object.defineProperty(options,Symbol('ignored'),{enumerable:true,get(){throw marker}});
 const watcher=fs.watch(file,options);result.push([encoding,trace,watcher._handle.hasRef()]);watcher.close();
}
for(const encoding of ['',false,0,null]){const watcher=fs.watch(file,{encoding,persistent:false});watcher.close();}
const options=Object.create({persistent:false});Object.defineProperty(options,'persistent',{value:false,enumerable:false});const watcher=fs.watch(file,options);result.push(['shadow',watcher._handle.hasRef()]);watcher.close();
fs.rmSync(dir,{recursive:true,force:true});process.nextTick(()=>console.log(JSON.stringify(result)));
