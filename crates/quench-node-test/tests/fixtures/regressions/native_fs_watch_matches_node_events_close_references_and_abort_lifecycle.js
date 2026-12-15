// timeout: 10
const fs=require('fs'),path=require('path'),os=require('os'),assert=require('assert');
const dir=fs.mkdtempSync(path.join(os.tmpdir(),'quench-watch-oracle-')),file=path.join(dir,'watched'),result=[];
fs.writeFileSync(file,'before');
const a=fs.watch(file),b=fs.watch(file,{encoding:'buffer'}),ha=a._handle;
result.push(['meta',a.constructor.name,Object.keys(a),Object.keys(ha),['close','ref','unref'].map(k=>[a[k].name,a[k].length,Object.hasOwn(a[k],'prototype')])]);
assert.strictEqual(a.ref(),a);assert.strictEqual(a.unref(),a);assert.strictEqual(ha.hasRef(),false);a.ref();assert.strictEqual(ha.hasRef(),true);
let seenA=false,seenB=false;
a.on('change',(kind,name)=>{if(seenA)return;seenA=true;result.push(['a',kind,name]);a.close();assert.strictEqual(a._handle,null);assert.strictEqual(ha.hasRef(),true);assert.strictEqual(a.close(),undefined);});
b.on('change',(kind,name)=>{if(seenB)return;seenB=true;assert(Buffer.isBuffer(name));result.push(['b',kind,name.toString()]);b.close();});
let closed=0;
for(const watcher of [a,b])watcher.on('close',()=>{closed++;if(closed===2){assert(seenA&&seenB);const ac=new AbortController();const aborted=fs.watch(file,{signal:ac.signal});aborted.on('close',()=>{result.push(['abort',aborted._handle]);const pre=fs.watch(file,{signal:AbortSignal.abort()});pre.on('close',()=>{result.push(['preabort',pre._handle]);fs.rmSync(dir,{recursive:true,force:true});console.log(JSON.stringify(result));});});ac.abort();}});
fs.writeFileSync(file,'after');
setTimeout(()=>{assert.strictEqual(closed,2);},100);
