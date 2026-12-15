const assert=require('node:assert'),fs=require('node:fs'),os=require('node:os'),path=require('node:path'),{pathToFileURL}=require('node:url');
(async()=>{
 const directory=fs.mkdtempSync(path.join(os.tmpdir(),'quench-import-meta-'));
 const filename=path.join(directory,'fixture.mjs');
 try {
  fs.writeFileSync(filename,'export const values=[import.meta.url,import.meta.filename,import.meta.dirname];');
  const {values}=await import(pathToFileURL(filename).href);
  assert.deepStrictEqual(values,[pathToFileURL(filename).href,filename,directory]);
  console.log(JSON.stringify(values));
 } finally {fs.rmSync(directory,{recursive:true,force:true});}
})().catch(error=>{console.error(error);process.exitCode=1});
