const fs=require('fs'),path=require('path'),os=require('os'),assert=require('assert'),url=require('url');
const dir=fs.mkdtempSync(path.join(os.tmpdir(),'quench-read-url-'));
const file=path.join(dir,'a space %.txt');fs.writeFileSync(file,'hello');
assert.strictEqual(fs.readFileSync(url.pathToFileURL(file),'utf8'),'hello');
for(const input of ['https://example.com/a','file://example.com/a','file:///a%2Fb']) {
  try { fs.readFileSync(new URL(input));assert.fail('invalid file URL accepted'); }
  catch(error) { console.log(error.name,error.code); }
}
console.log('file-url-read');fs.rmSync(dir,{recursive:true,force:true});
