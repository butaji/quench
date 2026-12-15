const fs=require('fs'),path=require('path'),os=require('os'),assert=require('assert'),Module=require('module');
const dir=fs.mkdtempSync(path.join(os.tmpdir(),'quench-parent-resolve-'));
fs.writeFileSync(path.join(dir,'dependency.cjs'),'throw Error("must not execute")');
const parent={id:path.join(dir,'noop.js'),filename:path.join(dir,'noop.js'),paths:Module._nodeModulePaths(dir)};
assert.strictEqual(Module._resolveFilename('./dependency.cjs',parent),path.join(dir,'dependency.cjs'));
assert.strictEqual(Module._resolveFilename('fs',parent),'fs');
assert.throws(()=>Module._resolveFilename('./missing.cjs',parent),{code:'MODULE_NOT_FOUND'});
console.log('parent-resolution');fs.rmSync(dir,{recursive:true,force:true});
