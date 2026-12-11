//! Node child-process conformance tests: commonjs cache.

use super::*;

#[test]
fn util_styles_match_node_ansi_aliases_cache_and_iterator_protocol() {
    let source = r#"const util=require('util');const colors=util.inspect.colors;
function print(format,text,options){try{console.log(JSON.stringify(util.styleText(format,text,options)))}catch(error){console.log(error.name,error.code,error.message)}}
for(const format of Object.getOwnPropertyNames(colors))print(format,'text',{validateStream:false});
for(const format of ['#fc0','#AAbbCc','#xyz','invalid',null,undefined])print(format,'text',{validateStream:false});
print(['bold','red'],'A'+util.styleText('blue','B',{validateStream:false})+'C',{validateStream:false});
print('dim',util.styleText('bold','bold',{validateStream:false})+'dim',{validateStream:false});
print('red','\ud800',{validateStream:false});
print('red','text',{validateStream:0});print(['red'],'text',{validateStream:0});
print('red','text',{stream:{}});
const alias=Object.getOwnPropertyDescriptor(colors,'grey');console.log(alias.enumerable,alias.configurable,alias.get.name,alias.set.name,colors.grey===colors.gray);
colors.red=[99,39];print('red','cached',{validateStream:false});print(['red'],'live',{validateStream:false});
const events=[];const formats=['unused'];formats[Symbol.iterator]=()=>({get next(){events.push('next getter');let n=0;return()=>{events.push('next');return n++?{done:true}:{done:false,value:'blue'}}}});
print(formats,'iterator',{validateStream:false});console.log(JSON.stringify(events));
const failing=['unused'];failing[Symbol.iterator]=()=>({next(){return {done:false,value:'invalid'}},return(){console.log('closed iterator');return {}}});print(failing,'text',{validateStream:false});
const stream={write(){},on(){},isTTY:true,getColorDepth(){return {valueOf(){return 4}}}};print('red','stream',{stream});
stream.getColorDepth=()=>3n;print('red','bigint depth',{stream});
console.log(typeof process.stdout.on,process.stdout instanceof require('events').EventEmitter);
"#;
    let observations = ["node", env!("CARGO_BIN_EXE_run-parallel")].map(|executable| {
        let mut command = Command::new(executable);
        command.args(["-e", source]);
        if executable != "node" {
            command.env(quench::shared_run::CHILD_RUNNER_ENV, "1");
        }
        quench_node_test::case_process::observe_command(command, Duration::from_secs(5)).unwrap()
    });
    for observation in &observations {
        assert!(!observation.timed_out);
        assert_eq!(
            observation.exit_code,
            Some(0),
            "{}",
            String::from_utf8_lossy(&observation.stderr)
        );
        assert!(observation.stderr.is_empty());
    }
    assert_eq!(
        String::from_utf8_lossy(&observations[0].stdout),
        String::from_utf8_lossy(&observations[1].stdout)
    );
}

#[test]
fn stack_locations_use_module_urls_and_commonjs_paths() {
    let directory = tempfile::tempdir().unwrap();
    let entry = directory.path().join("entry space # ü.mjs");
    let helper = directory.path().join("capture.cjs");
    std::fs::write(
        &helper,
        r#"
exports.capture = function capture() {
  const previous = Error.prepareStackTrace;
  Error.prepareStackTrace = (_, sites) => sites;
  const target = {};
  Error.captureStackTrace(target);
  const sites = target.stack;
  Error.prepareStackTrace = previous;
  return sites;
};
"#,
    )
    .unwrap();
    std::fs::write(
        &entry,
        r#"
import assert from 'node:assert/strict';
import { fileURLToPath } from 'node:url';
import helper from './capture.cjs';
function caller() { return helper.capture(); }
const sites = caller();
const own = sites.find(site => site.getFunctionName() === 'caller');
const common = sites.find(site => site.getFunctionName() === 'capture');
assert.equal(own.getFileName(), import.meta.url);
assert.equal(common.getFileName(), fileURLToPath(new URL('./capture.cjs', import.meta.url)));
assert(own.toString().includes(import.meta.url));
assert(common.toString().includes(common.getFileName()));
console.log('stack-source-identities');
"#,
    )
    .unwrap();
    for executable in ["node", env!("CARGO_BIN_EXE_run-parallel")] {
        let mut command = Command::new(executable);
        command.arg(&entry);
        if executable != "node" {
            command.env(quench::shared_run::CHILD_RUNNER_ENV, "1");
        }
        let result =
            quench_node_test::case_process::observe_command(command, Duration::from_secs(15))
                .unwrap();
        assert_eq!(
            result.exit_code,
            Some(0),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        assert_eq!(result.stdout, b"stack-source-identities\n");
        assert!(result.stderr.is_empty());
    }
}

#[test]
fn cli_print_evaluates_script_statements_and_language_completion_like_node() {
    for source in [
        "const x=1; x+2",
        "var x=4; x*3",
        "'first'; const x=1;",
        "if(true){7}else{9}",
        "globalThis.eval=()=>99; 5",
        "const t=require('timers/promises'); t.setTimeout(1000,null,{ref:false}).then(()=>{throw Error('unreferenced timer fired')});",
    ] {
        let observations = ["node", env!("CARGO_BIN_EXE_run-parallel")].map(|executable| {
            let mut command = Command::new(executable);
            command.args(["-pe", source]);
            if executable != "node" {
                command.env(quench::shared_run::CHILD_RUNNER_ENV, "1");
            }
            quench_node_test::case_process::observe_command(command, Duration::from_secs(5))
                .unwrap()
        });
        for observation in &observations {
            assert!(!observation.timed_out);
            assert_eq!(
                observation.exit_code,
                Some(0),
                "{}",
                String::from_utf8_lossy(&observation.stderr)
            );
            assert!(observation.stderr.is_empty());
        }
        if !source.contains("t.setTimeout") {
            assert_eq!(observations[0].stdout, observations[1].stdout);
        }
    }
}

#[test]
fn cli_eval_builtin_globals_preserve_lazy_descriptors_cache_and_assignment() {
    compare_node_stream_source(
        r#"
'use strict';
const out=[];
function descriptor(name){const d=Object.getOwnPropertyDescriptor(globalThis,name);return !d?null:[d.enumerable,d.configurable,typeof d.get,typeof d.set,d.get&&[d.get.name,d.get.length,Object.hasOwn(d.get,'prototype')],d.set&&[d.set.name,d.set.length,Object.hasOwn(d.set,'prototype')]]}
for(const name of ['vm','fs','path','util','buffer','fs/promises','_http_agent'])out.push(['initial',name,descriptor(name)]);
const before=Object.getOwnPropertyDescriptor(globalThis,'vm');
try{const value=vm;const after=Object.getOwnPropertyDescriptor(globalThis,'vm');out.push(['load',value===require('vm'),descriptor('vm'),before.get===after.get,before.set===after.set])}catch(e){out.push(['load-error',e.name,e.message])}
try{vm=123;out.push(['assign',vm,Object.getOwnPropertyDescriptor(globalThis,'vm')])}catch(e){out.push(['assign-error',e.name,e.message])}
console.log(JSON.stringify(out));
"#,
    );
}

#[test]
fn cli_eval_builtin_globals_use_original_module_identity_and_mutable_require_hook() {
    compare_node_stream_source(
        r#"
'use strict';
const M=require('module'),original=M.prototype.require,out=[];
M.prototype.require=function(name){out.push(['require-hook',name,this.id,this.filename,this.loaded]);if(name==='vm')return {fromHook:1};return original.call(this,name)};
try{const first=vm;M.prototype.require=function(){throw new Error('second require must not run')};out.push(['cached',first===vm,first.fromHook])}catch(e){out.push(['error',e.name,e.message])}
M.prototype.require=original;
console.log(JSON.stringify(out));
"#,
    );
}

#[test]
fn cli_eval_builtin_accessors_preserve_blocked_cache_inherited_setters_and_errors() {
    compare_node_stream_source(
        r#"
'use strict';
const M=require('module'),original=M.prototype.require,out=[];
let calls=0;
M.prototype.require=function(name){if(name==='fs'){calls++;return {calls}}return original.call(this,name)};
Object.defineProperty(globalThis,'fs',{configurable:false});
const a=fs,b=fs;out.push(['blocked-cache',a.calls,b.calls,a===b]);
try{fs=1}catch(e){out.push(['blocked-set',e.name,e.message])}
M.prototype.require=original;
let seen=[];
Object.defineProperty(Object.getPrototypeOf(globalThis),'path',{set(v){seen.push([this===globalThis,v])},configurable:true});
path=4;out.push(['inherited-setter',seen,Object.hasOwn(globalThis,'path')]);
delete Object.getPrototypeOf(globalThis).path;
const marker={};M.prototype.require=function(){throw marker};
try{void vm}catch(e){out.push(['original-error',e===marker])}
M.prototype.require=original;
console.log(JSON.stringify(out));
"#,
    );
}

#[test]
fn synchronous_esm_require_preserves_namespaces_live_bindings_errors_and_later_imports() {
    let directory = tempfile::tempdir().unwrap();
    for (name, source) in [
        ("plain.mjs", "export let n=1;export function inc(){n++}"),
        (
            "default.mjs",
            "export default function f(){return 42};export let n=1;export function inc(){n++}",
        ),
        (
            "marker.mjs",
            "export default 42;export const __esModule=false;",
        ),
        (
            "special.mjs",
            "const value={answer:42};export {value as 'module.exports'};export default 7;",
        ),
        (
            "async.mjs",
            "globalThis.asyncStarted=true;await 0;export const done=true;",
        ),
        (
            "parent.mjs",
            "import './async.mjs';globalThis.parentExecuted=true;export const done=true;",
        ),
        ("cycle.mjs", "import './cycle.cjs';export const n=1;"),
        ("cycle.cjs", "module.exports=require('./cycle.mjs');"),
    ] {
        std::fs::write(directory.path().join(name), source).unwrap();
    }
    let entry = directory.path().join("entry.cjs");
    std::fs::write(&entry,r#"
(async()=>{
const out=[];
for(const name of ['plain','default','marker','special']){
 const value=require('./'+name+'.mjs');const ns=await import('./'+name+'.mjs');
 out.push([name,value===require('./'+name+'.mjs'),value===ns,Object.getPrototypeOf(value)===null,Object.isExtensible(value),Reflect.ownKeys(value).map(k=>String(k))]);
 if(value.inc){value.inc();out.push([name,value.n,ns.n]);}
 if(value.default)out.push(['default',typeof value.default,value.__esModule]);
}
for(const name of ['parent','async','cycle']){
 let previous;
 for(let count=0;count<2;count++)try{require('./'+name+'.mjs');throw Error('unexpected success')}catch(e){
  out.push([name,e.name,e.code,e.message,previous===e,e.requireStack,Object.getOwnPropertyDescriptor(e,'requireStack')]);previous=e;
 }
}
out.push(['not started',globalThis.asyncStarted===undefined,globalThis.parentExecuted===undefined]);
const asyncNS=await import('./parent.mjs');out.push(['async imported',asyncNS.done,globalThis.asyncStarted,globalThis.parentExecuted]);
console.log(JSON.stringify({complete:true,out}));
})().catch(e=>{console.error(e.stack);process.exitCode=1});
"#).unwrap();
    let observations = ["node", env!("CARGO_BIN_EXE_run-parallel")].map(|executable| {
        let mut command = Command::new(executable);
        command.arg(&entry);
        if executable != "node" {
            command.env(quench::shared_run::CHILD_RUNNER_ENV, "1");
        }
        quench_node_test::case_process::observe_command(command, Duration::from_secs(20)).unwrap()
    });
    for result in &observations {
        assert!(!result.timed_out);
        assert_eq!(
            result.exit_code,
            Some(0),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        assert!(result.stderr.is_empty());
        let value: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
        assert_eq!(value["complete"], true);
    }
    assert_eq!(observations[0].stdout, observations[1].stdout);
}

/// The CommonJS entry of the cache mutation test: its cache, record, reload and ESM checks as JSON.
const COMMONJS_CACHE_SCRIPT: &str = r#"
const Module=require('node:module');const original=Module._cache;const out=[];
out.push(['identity',require.cache===original,Object.getPrototypeOf(original)===null,original[__filename]===module]);
out.push(['private',Object.keys(original).every(key=>!key.includes('/lib/internal/')&&!key.includes('\0'))]);
const filename=require.resolve('./value.cjs');const a=require('./value.cjs');
out.push(['record',original[filename].loaded,original[filename].exports===a,original[filename].parent===module]);
delete require.cache[filename];const b=require('./value.cjs');out.push(['reload',a!==b,a.n,b.n]);
const json=require.resolve('./data.json');original[json]={loaded:true,exports:{mock:42}};
out.push(['substitution',require('./data.json')]);delete original[json];out.push(['json',require('./data.json')]);
const actualFs=require('node:fs');original.fs={loaded:true,exports:{mock:'fs'}};
out.push(['builtin',require('fs'),require('node:fs')===actualFs]);delete original.fs;
const descriptor=Object.getOwnPropertyDescriptor(Module,'_cache');
out.push(['descriptor',descriptor.writable,descriptor.enumerable,descriptor.configurable]);
Module._cache=Object.create(null);const fresh=Module._cache;const c=require('./value.cjs');
out.push(['replace',require.cache===original,c.cache===fresh,c.n,fresh[filename].exports===c]);
require.cache={unused:true};out.push(['require property',require('./value.cjs')===c,Module._cache===fresh]);
require.cache=original;Module._cache=original;
globalThis.failure={tag:'failure'};const bad=require.resolve('./failure.cjs');
for(let count=0;count<2;count++)try{require('./failure.cjs')}catch(e){out.push(['failure',e===failure,Object.hasOwn(original,bad),module.children.some(child=>child.filename===bad)]);}
const events=[];const proxied=new Proxy(original,{
 get(target,key){if(key===filename)events.push('get');return Reflect.get(target,key)},
 set(target,key,value){if(key===filename)events.push('set');return Reflect.set(target,key,value)},
 deleteProperty(target,key){if(key===bad)events.push('delete');return Reflect.deleteProperty(target,key)}
});
Module._cache=proxied;delete original[filename];const d=require('./value.cjs');
try{require('./failure.cjs')}catch(e){out.push(['proxy failure',e===failure]);}
out.push(['proxy',d.cache===proxied,events]);Module._cache=original;
for(const name of ['default','namespace']){
 const path=require.resolve('./'+name+'.mjs');const first=require(path);delete original[path];const second=require(path);
 out.push(['esm',name,first===second,Object.getPrototypeOf(second)===null]);
}
console.log(JSON.stringify({complete:true,out}));
"#;

#[test]
fn commonjs_cache_mutation_replacement_and_esm_reload_match_node() {
    let directory = tempfile::tempdir().unwrap();
    for (name, source) in [
        (
            "value.cjs",
            "globalThis.loads=(globalThis.loads||0)+1;module.exports={n:loads,cache:require.cache};",
        ),
        ("data.json", "{\"n\":1}"),
        ("failure.cjs", "throw globalThis.failure;"),
        ("default.mjs", "export default 42;"),
        ("namespace.mjs", "export const n=42;"),
    ] {
        std::fs::write(directory.path().join(name), source).unwrap();
    }
    let entry = directory.path().join("entry.cjs");
    std::fs::write(&entry, COMMONJS_CACHE_SCRIPT).unwrap();
    let observations = ["node", env!("CARGO_BIN_EXE_run-parallel")].map(|executable| {
        let mut command = Command::new(executable);
        command.arg(&entry);
        if executable != "node" {
            command.env(quench::shared_run::CHILD_RUNNER_ENV, "1");
        }
        quench_node_test::case_process::observe_command(command, Duration::from_secs(20)).unwrap()
    });
    for result in &observations {
        assert!(!result.timed_out);
        assert_eq!(
            result.exit_code,
            Some(0),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        assert!(result.stderr.is_empty());
        let value: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
        assert_eq!(value["complete"], true);
    }
    assert_eq!(observations[0].stdout, observations[1].stdout);
}

#[test]
fn ambiguous_commonjs_sources_detect_esm_syntax_await_and_wrapper_bindings() {
    let directory = tempfile::tempdir().unwrap();
    for (name, source) in [
        ("esm.js", "export const n=42;"),
        ("meta.js", "globalThis.detectedMeta=import.meta.url;"),
        (
            "lexical.js",
            "const require=42;globalThis.detectedLexical=require;",
        ),
        (
            "destructure.js",
            "const {x:exports}={x:42};globalThis.detectedDestructure=exports;",
        ),
        ("script.js", "var require;module.exports=42;return;"),
        ("string.js", "module.exports='export { imaginary }';"),
        ("await-name.js", "var await=8;module.exports=await/2/2;"),
        ("dynamic.js", "module.exports=()=>import('./esm.js');"),
        (
            "async.js",
            "globalThis.detectedStarted=true;await 0;globalThis.detectedFinished=true;",
        ),
        ("hashbang.js", "#!/usr/bin/env node\nexport const n=42;"),
        ("bom.js", "\u{feff}export const n=42;"),
        ("common/package.json", "{\"type\":\"commonjs\"}"),
        ("common/value.js", "module.exports=42;"),
        ("common/explicit.mjs", "export const n=42;"),
        ("common/no-extension", "module.exports=42;"),
        ("module/package.json", "{\"type\":\"module\"}"),
        ("module/value.js", "export const n=42;"),
        ("module/explicit.cjs", "module.exports=42;"),
        ("module/no-extension", "export const n=42;"),
        ("module/unregistered.txt", "module.exports=42;"),
        ("unknown/package.json", "{\"type\":\"other\"}"),
        ("unknown/value.js", "export const n=42;"),
        ("node_modules/pkg/package.json", "{}"),
        ("node_modules/pkg/index.js", "export const n=42;"),
    ] {
        let path = directory.path().join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, source).unwrap();
    }
    let entry = directory.path().join("entry.cjs");
    std::fs::write(&entry, r#"
(async()=>{
const out=[];
for(const file of ['esm.js','meta.js','lexical.js','destructure.js','script.js','string.js','await-name.js','hashbang.js','bom.js','common/value.js','common/explicit.mjs','common/no-extension','module/value.js','module/explicit.cjs','module/no-extension','module/unregistered.txt','unknown/value.js','node_modules/pkg/index.js']){
 const value=require('./'+file);out.push([file,typeof value,typeof value==='object'?Object.keys(value):value,typeof value==='object'?value.n:null]);
}
out.push(['effects',detectedMeta.endsWith('/meta.js'),detectedLexical,detectedDestructure]);
out.push(['dynamic',(await require('./dynamic.js')()).n]);
try{require('./async.js');throw Error('unexpected success')}catch(e){out.push(['async',e.name,e.code,globalThis.detectedStarted===undefined]);}
await import('./async.js');out.push(['later',detectedStarted,detectedFinished]);
console.log(JSON.stringify({complete:true,out}));
})().catch(e=>{console.error(e.stack);process.exitCode=1});
"#).unwrap();
    let observations = ["node", env!("CARGO_BIN_EXE_run-parallel")].map(|executable| {
        let mut command = Command::new(executable);
        command.arg(&entry);
        if executable != "node" {
            command.env(quench::shared_run::CHILD_RUNNER_ENV, "1");
        }
        quench_node_test::case_process::observe_command(command, Duration::from_secs(20)).unwrap()
    });
    for result in &observations {
        assert!(!result.timed_out);
        assert_eq!(
            result.exit_code,
            Some(0),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        assert!(
            result.stderr.is_empty(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        let value: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
        assert_eq!(value["complete"], true);
    }
    assert_eq!(
        String::from_utf8_lossy(&observations[0].stdout),
        String::from_utf8_lossy(&observations[1].stdout)
    );
}

#[test]
fn cli_version_aliases_use_the_configured_sdk_and_short_circuit_before_guest_execution() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-cli-version-order.js"),
        &[],
    );
}

#[test]
fn module_cache_protocol_types_come_from_configured_sdk_and_preserve_native_descriptors() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-module-cache-protocol.js"),
        &["--expose-internals", "--no-warnings"],
    );
}

#[test]
fn require_resolve_options_paths_resolve_paths_and_global_paths_match_node() {
    compare_node_stream_source(
        r#"
const fs=require('fs'),path=require('path'),os=require('os');
const root=fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(),'resolve-paths-')));
fs.mkdirSync(path.join(root,'node_modules','pkg'),{recursive:true});
fs.writeFileSync(path.join(root,'node_modules','pkg','index.js'),'');
fs.writeFileSync(path.join(root,'local.js'),'');
const out=[],rel=p=>typeof p==='string'?p.replace(root,'<root>'):p;
const t=f=>{try{out.push(f())}catch(e){out.push([e.name,e.code,e.message.split('\n')[0].replace(root,'<root>')])}};
t(()=>rel(require.resolve('pkg',{paths:[root]})));
t(()=>rel(require.resolve('./local.js',{paths:[root]})));
t(()=>rel(require.resolve('pkg',{paths:[path.join(root,'missing'),root]})));
t(()=>rel(require.resolve('pkg/index.js',{paths:[path.join(root,'node_modules','pkg')]})));
t(()=>require.resolve('pkg',{paths:'x'}));
t(()=>require.resolve('pkg',{paths:[1]}));
t(()=>require.resolve('missing-pkg',{paths:[root]}));
t(()=>require.resolve('fs',{paths:[]}));
t(()=>require.resolve.paths('fs'));
t(()=>require.resolve.paths('node:fs'));
t(()=>[require.resolve.paths.name,require.resolve.paths.length,typeof require('module').createRequire(root+'/').resolve.paths]);
t(()=>require.resolve.paths('..x').length);
t(()=>require('module').globalPaths.slice(-1)[0].endsWith(path.join('lib','node')));
fs.rmSync(root,{recursive:true,force:true});
console.log(JSON.stringify(out));
"#,
    );
}
