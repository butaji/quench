//! Node child-process conformance tests: module loader.

use super::*;

#[test]
fn module_constructor_and_compile_preserve_receiver_exports_and_parent() {
    compare_node_stream_source(
        r#"
const assert=require('node:assert'),Module=require('node:module');
assert.strictEqual(typeof Module,'function');assert.strictEqual(Module.Module,Module);
assert.strictEqual(Module.length,0);assert.strictEqual(Module.name,'Module');
const parent={children:[]};const m=new Module('/a/b.js',parent);
assert(m instanceof Module);assert.strictEqual(m.constructor,Module);
assert.deepStrictEqual(Object.keys(m),['id','path','exports','filename','loaded','children']);
assert.strictEqual(m.id,'/a/b.js');assert.strictEqual(m.path,'/a');
assert.strictEqual(m.filename,null);assert.strictEqual(m.loaded,false);
assert.strictEqual(m.parent,parent);assert.strictEqual(parent.children[0],m);
const replacement={};m.parent=replacement;assert.strictEqual(m.parent,replacement);
assert.strictEqual(m.require('node:assert'),assert);
const result=m._compile('exports.value=42;exports.info=[__filename,__dirname,module.filename,module.loaded,this===exports,arguments.length];','/virtual/file.cjs');
assert.strictEqual(result,undefined);assert.deepStrictEqual(m.exports,{value:42,info:['/virtual/file.cjs','/virtual',null,false,true,5]});
assert.strictEqual(m.filename,null);assert.strictEqual(m.loaded,false);
m._compile('#!/usr/bin/node\nmodule.exports={replacement:true};','virtual.cjs');
assert.deepStrictEqual(m.exports,{replacement:true});
m._compile('\uFEFFmodule.exports={bom:true};','virtual.cjs');assert.deepStrictEqual(m.exports,{bom:true});
const getter=Object.getOwnPropertyDescriptor(Module.prototype,'constructor');
assert.strictEqual(typeof getter.get,'function');assert.strictEqual(getter.set,undefined);
assert.strictEqual(getter.enumerable,false);assert.strictEqual(getter.configurable,false);
assert.throws(()=>new Module(null),e=>e.code==='ERR_INVALID_ARG_TYPE');
assert.throws(()=>Module('bare'),TypeError);
console.log(JSON.stringify([m.id,m.path,m.loaded,m.exports,Module.prototype._compile.length]));
"#,
    );
}

#[test]
fn application_internal_module_names_do_not_receive_node_bootstrap_transforms() {
    let directory = tempfile::tempdir().unwrap();
    std::fs::write(
        directory.path().join("package.json"),
        r#"{"type":"commonjs"}"#,
    )
    .unwrap();
    for (name, source) in [
        (
            "crypto/util.js",
            "const kHandle = Symbol('kHandle'); module.exports=[kHandle.description,Symbol.keyFor(kHandle)===undefined];",
        ),
        (
            "per_context/primordials.js",
            "module.exports='application-primordials';",
        ),
        (
            "bootstrap/realm.js",
            "module.exports=[typeof getInternalBinding,typeof getLinkedBinding];",
        ),
    ] {
        let file = directory.path().join("internal").join(name);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, source).unwrap();
    }
    let source = format!(
        "const p={};console.log(JSON.stringify(['crypto/util','per_context/primordials','bootstrap/realm'].map(name=>require(p+'/internal/'+name+'.js'))));",
        serde_json::to_string(&directory.path().to_string_lossy()).unwrap()
    );
    compare_node_stream_source(&source);
}

#[test]
fn missing_internal_bindings_throw_native_module_errors_with_original_descriptors() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-internal-binding-missing-error.js"),
        &["--no-warnings", "--expose-internals"],
    );
}
