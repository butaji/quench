//! Node child-process conformance tests: commonjs namespaces.

use super::*;

#[test]
fn commonjs_namespace_static_prefix_uses_syntax_and_matches_node() {
    compare_node_stream_source(
        r#"
const fs=require('fs'),path=require('path'),os=require('os'),assert=require('assert');
const dir=fs.mkdtempSync(path.join(os.tmpdir(),'quench-cjs-export-prefix-'));
const sources={accessor:"const refresh=()=>1,resolve=()=>2;module.exports={refresh,resolve,get path(){return '.';}};",nested:"const before=1,after=2;module.exports={before,nested:{x:1},after};",literal:"const later=2;module.exports={first:1,later};",assignments:"const text='exports.fake=1';/* exports.comment=1 */module.exports['hyphen-name']=3;module.exports.for=4;function unused(){exports.never=5;} exports.compound+=1;exports.logical ||=3;"};
const expressions=['value','value.x','value["x"]','value?.x','fn()','fn+1','true','null','undefined','this','new Date()','function(){}','class{}','async()=>1','/x/','`x`','"text"','1','-1','(value)','\\u0076alue','π'];
const properties=[...expressions.map(value=>'b:'+value),'...value','...require("./spread.cjs")','...value.x','b(){}','async b(){}','get b(){return 1}','set b(x){}','*b(){}','"b"(){}','["b"]:value','b:value /* hi */','b:π','b:v\\u0061lue'];
fs.writeFileSync(path.join(dir,'spread.cjs'),'exports.spread=1');
for(const [index,property] of properties.entries()) sources['prefix-'+index]='const value={x:1},fn=()=>1,π=value;module.exports={a:value,'+property+',c:value}';
(async()=>{for(const [name,source] of Object.entries(sources)){const file=path.join(dir,name+'.cjs');fs.writeFileSync(file,source);const namespace=await import(file);assert.strictEqual(namespace.default,require(file));assert.strictEqual(namespace['module.exports'],namespace.default);console.log(name,Object.keys(namespace).join(','));if(name==='accessor'){assert.strictEqual(namespace.refresh(),1);assert.strictEqual(namespace.resolve(),2);}if(name==='assignments'){assert(!Object.hasOwn(namespace,'fake'));assert(!Object.hasOwn(namespace,'comment'));assert.strictEqual(namespace['hyphen-name'],3);assert.strictEqual(namespace.for,4);}}fs.rmSync(dir,{recursive:true,force:true});})();
"#,
    );
}

#[test]
fn commonjs_namespace_follows_static_require_reexports_and_cycles() {
    compare_node_stream_source(
        r#"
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
"#,
    );
}

#[test]
fn public_commonjs_wrappers_have_five_parameters_and_no_internal_bindings() {
    compare_node_stream_source(
        r#"
const fs=require('fs'),path=require('path'),os=require('os'),assert=require('assert');
const dir=fs.mkdtempSync(path.join(os.tmpdir(),'quench-cjs-wrapper-'));
const file=path.join(dir,'module.cjs');
fs.writeFileSync(file,'const primordials=42;module.exports=[arguments.length,primordials,typeof internalBinding]');
assert.deepStrictEqual(require(file),[5,42,'undefined']);
console.log('public-cjs-wrapper');fs.rmSync(dir,{recursive:true,force:true});
"#,
    );
}

#[test]
fn native_commonjs_realm_reuses_canonical_private_util_binding() {
    // This host bootstrap adapter is intentionally not a require-able Node module.
    let mut command = Command::new(env!("CARGO_BIN_EXE_run-parallel"));
    command.args([
        "--no-warnings",
        "--expose-internals",
        "-e",
        include_str!("../../node-tests/test-native-realm-private-binding.js"),
    ]);
    command.env(quench::shared_run::CHILD_RUNNER_ENV, "1");
    let observation =
        quench_node_test::case_process::observe_command(command, Duration::from_secs(15)).unwrap();
    assert!(!observation.timed_out);
    assert_eq!(
        observation.exit_code,
        Some(0),
        "{}",
        String::from_utf8_lossy(&observation.stderr)
    );
    assert!(observation.stderr.is_empty());
    assert_eq!(observation.stdout, b"native-realm-binding-identity-ok\n");
}
