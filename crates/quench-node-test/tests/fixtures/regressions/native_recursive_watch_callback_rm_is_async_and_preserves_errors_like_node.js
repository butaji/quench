const fs=require('fs'),path=require('path'),os=require('os'),assert=require('assert');
const dir=fs.mkdtempSync(path.join(os.tmpdir(),'quench-rm-callback-')),file=path.join(dir,'file');fs.writeFileSync(file,'data');let synchronous=true;
fs.rm(file,error=>{assert(!synchronous);assert.strictEqual(error,null);assert(!fs.existsSync(file));fs.rm(file,(error)=>{assert.strictEqual(error.code,'ENOENT');fs.rm(file,{force:true},(error)=>{assert.strictEqual(error,null);fs.rmSync(dir,{recursive:true,force:true});console.log('callback-rm');});});});synchronous=false;
