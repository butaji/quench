const fs=require('fs'),path=require('path'),os=require('os'),assert=require('assert');
const dir=fs.mkdtempSync(path.join(os.tmpdir(),'quench-cjs-wrapper-'));
const file=path.join(dir,'module.cjs');
fs.writeFileSync(file,'const primordials=42;module.exports=[arguments.length,primordials,typeof internalBinding]');
assert.deepStrictEqual(require(file),[5,42,'undefined']);
console.log('public-cjs-wrapper');fs.rmSync(dir,{recursive:true,force:true});
