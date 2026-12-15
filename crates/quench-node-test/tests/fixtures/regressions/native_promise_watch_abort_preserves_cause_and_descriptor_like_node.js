const fs=require('fs'),fsp=require('fs/promises'),path=require('path'),os=require('os'),assert=require('assert');
const dir=fs.mkdtempSync(path.join(os.tmpdir(),'quench-pwatch-abort-'));
(async()=>{const result=[];for(const pre of [false,true]){const ac=new AbortController(),marker={original:true};if(pre)ac.abort(marker);const watcher=fsp.watch(dir,{signal:ac.signal});const pending=watcher.next();if(!pre)ac.abort(marker);
try{await pending;assert.fail('expected abort')}catch(error){assert.strictEqual(error.cause,marker);assert.strictEqual(error.code,'ABORT_ERR');const d=Object.getOwnPropertyDescriptor(error,'cause');result.push([pre,error.name,error.constructor.name,Object.keys(error),[d.enumerable,d.writable,d.configurable]]);}}
fs.rmSync(dir,{recursive:true,force:true});console.log(JSON.stringify(result));})();
