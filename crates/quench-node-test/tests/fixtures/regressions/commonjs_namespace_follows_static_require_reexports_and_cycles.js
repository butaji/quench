const fs=require('fs'),path=require('path'),os=require('os'),assert=require('assert');
const dir=fs.mkdtempSync(path.join(os.tmpdir(),'quench-cjs-reexports-'));
fs.writeFileSync(path.join(dir,'leaf.cjs'), 'exports.answer=42; exports.forwardRef=x=>x;');
fs.writeFileSync(path.join(dir,'index.cjs'), "module.exports = require('./bridge.cjs');");
fs.writeFileSync(path.join(dir,'bridge.cjs'), "module.exports = require('./leaf.cjs');");
fs.writeFileSync(path.join(dir,'cycle-a.cjs'), "exports.a=1;if(false)module.exports=require('./cycle-b.cjs');");
fs.writeFileSync(path.join(dir,'cycle-b.cjs'), "exports.b=2;if(false)module.exports=require('./cycle-a.cjs');");
(async()=>{
  const file=path.join(dir,'index.cjs'), ns=await import(file);
  assert.strictEqual(ns.default,require(file));
  assert.strictEqual(ns.answer,42); assert.strictEqual(ns.forwardRef(7),7);
  console.log(Object.keys(ns).join(','));
  const cycle=await import(path.join(dir,'cycle-a.cjs'));
  console.log(Object.keys(cycle).join(','));
  fs.rmSync(dir,{recursive:true,force:true});
})();
