// timeout: 10
const fs=require('fs'),assert=require('assert'),path=require('path'),os=require('os'),result=[];
for(const ignore of [123,'',[123],['']]){
 try{fs.watch('.',{ignore});assert.fail('expected rejection')}catch(error){result.push([error.name,error.code,error.message,Object.keys(error)]);}
}
for(const encoding of [true,1,Symbol('encoding'),'invalid']){
 try{fs.watch('.',{encoding});assert.fail('expected rejection')}catch(error){result.push([error.name,error.code,error.message]);}
}
const dir=fs.mkdtempSync(path.join(os.tmpdir(),'quench-watch-ignore-'));
const trace=[],re=/\.tmp$/;re.exec=()=>{throw new Error('public exec consulted')};
const watcher=fs.watch(dir,{ignore:['*.log',re,function(name){trace.push([Array.isArray(this),this.length]);return name.startsWith('.')} ]});
watcher.on('change',(kind,name)=>{
 assert.strictEqual(name,'keep.txt');watcher.close();
});
watcher.on('close',()=>{assert(trace.length>0);assert(trace.every(row=>row[0]&&row[1]===3));result.push(['kept',trace[trace.length-1]]);fs.rmSync(dir,{recursive:true,force:true});console.log(JSON.stringify(result));});
for(const name of ['ignored.log','ignored.tmp','.hidden','keep.txt'])fs.writeFileSync(path.join(dir,name),'data');
