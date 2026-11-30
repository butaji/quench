//! Node child-process conformance tests: fs metadata.

use super::*;

#[test]
fn module_path_to_file_url_uses_guest_cwd_and_original_resolver_hooks() {
    compare_node_stream_source(
        r#"
const fs=require('fs'),path=require('path'),os=require('os'),assert=require('assert'),{pathToFileURL}=require('url');
const dir=fs.mkdtempSync(path.join(os.tmpdir(),'quench-file-url-cwd-')),before=process.cwd();
fs.mkdirSync(path.join(dir,'test'),{recursive:true});fs.mkdirSync(path.join(dir,'tests/node/test'),{recursive:true});fs.writeFileSync(path.join(dir,'test/target'),'ordinary');fs.writeFileSync(path.join(dir,'tests/node/test/target'),'other');process.chdir(dir);
assert.strictEqual(pathToFileURL('./test/target').pathname,dir+'/test/target');assert.strictEqual(pathToFileURL('./test/').pathname,dir+'/test/');
const resolve=path.posix.resolve,marker={};path.posix.resolve=function(value){assert.strictEqual(this,path.posix);assert.strictEqual(value,'input/');return '/hook/dir';};assert.strictEqual(pathToFileURL('input/').href,'file:///hook/dir/');path.posix.resolve=()=>{throw marker};assert.throws(()=>pathToFileURL('input'),e=>e===marker);path.posix.resolve=resolve;
assert.throws(()=>pathToFileURL('input',{get windows(){throw marker}}),e=>e===marker);process.chdir(before);fs.rmSync(dir,{recursive:true,force:true});console.log('cwd-and-resolver');
"#,
    );
}

#[test]
fn posix_resolve_validates_only_consumed_paths_and_queries_cwd_lazily() {
    const SOURCE: &str = r#"
const assert=require('assert'),path=require('path').posix,marker={},result=[];let calls=0;
process.cwd=()=>{calls++;throw marker};
assert.strictEqual(path.resolve('/absolute','leaf'),'/absolute/leaf');
assert.strictEqual(path.resolve({get toString(){throw 'unused path'}},'/absolute','leaf'),'/absolute/leaf');
assert.throws(()=>path.resolve('/absolute',42),{code:'ERR_INVALID_ARG_TYPE'});
assert.strictEqual(calls,0);
for(const args of [[],['.'],[''],['relative']])assert.throws(()=>path.resolve(...args),error=>error===marker);
result.push(calls);process.cwd=()=>{calls++;return '/parent/base'};
result.push(path.resolve('relative'),path.resolve('/root','..','leaf'),calls);
for(const args of [[],['.'],['']]) {let reads=0;process.cwd=()=>++reads===1?'relative':'/second';result.push(path.resolve(...args),reads)}
console.log(JSON.stringify(result));
"#;
    let observations = ["node", env!("CARGO_BIN_EXE_run-parallel")].map(|executable| {
        let mut command = Command::new(executable);
        command.args(["-e", SOURCE]);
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
    assert_eq!(observations[0].stdout, observations[1].stdout);
}

#[test]
fn filesystem_relative_paths_follow_chdir_without_repository_aliases() {
    compare_node_stream_source(
        r#"
const fs=require('node:fs'),os=require('node:os'),path=require('node:path'),assert=require('node:assert');
const original=process.cwd(),dir=fs.mkdtempSync(path.join(os.tmpdir(),'quench-relative-paths-')),out=[];
try {
 for(const relative of ['test/common/index.js','tests/node/test/common/index.js']){const file=path.join(dir,relative);fs.mkdirSync(path.dirname(file),{recursive:true});fs.writeFileSync(file,'application-owned:'+relative);}
 process.chdir(dir);
 for(const relative of ['test/common/index.js','tests/node/test/common/index.js']){const content='application-owned:'+relative;assert.strictEqual(fs.readFileSync(relative,'utf8'),content);assert.strictEqual(fs.statSync(relative).size,Buffer.byteLength(content));out.push([relative,fs.readFileSync(relative,'utf8')]);}
} finally {process.chdir(original);fs.rmSync(dir,{recursive:true,force:true});}
console.log(JSON.stringify(out));
"#,
    );
}

#[test]
fn filesystem_metadata_file_urls_validate_scheme_host_and_encoded_separators() {
    compare_node_stream_source(
        r#"
const fs=require('node:fs'),assert=require('node:assert'),out=[];
const cases=[['https://example.org/','ERR_INVALID_URL_SCHEME'],['file://example.org/','ERR_INVALID_FILE_URL_HOST'],['file:///a%2Fb','ERR_INVALID_FILE_URL_PATH']];
for(const [input,code] of cases){
 const path=new URL(input);assert.strictEqual(fs.existsSync(path),false);
 for(const name of ['statSync','lstatSync','statfsSync']){assert.throws(()=>fs[name](path),e=>{out.push([name,e.name,e.code,e.message]);return e.code===code});}
 for(const name of ['stat','lstat','statfs']){let called=false;assert.throws(()=>fs[name](path,()=>{called=true}),e=>{out.push([name,e.name,e.code,e.message]);return e.code===code});assert.strictEqual(called,false);}
}
for(const name of ['statSync','lstatSync'])assert.strictEqual(fs[name](new URL('file:///')).isDirectory(),true);
console.log(JSON.stringify(out));
"#,
    );
}

#[test]
fn filesystem_metadata_callback_exceptions_escape_without_second_delivery() {
    for method in ["stat", "lstat", "statfs"] {
        for missing in [false, true] {
            let source = format!(
                r#"
const fs=require('node:fs');
const marker={{}},method={method:?};let count=0;
process.on('uncaughtException',error=>console.log('uncaught',error===marker,count));
fs[method]({path},function(error,stats){{count++;console.log('callback',count,error===null,!!stats);throw marker;}});
"#,
                path = if missing {
                    "'/quench-metadata-missing-'+process.pid"
                } else {
                    "'/'"
                },
            );
            compare_node_stream_source(&source);
        }
    }
}

#[test]
fn file_url_conversion_observes_url_like_getters_options_and_primordials() {
    compare_node_stream_source(
        r#"
const {fileURLToPath}=require('node:url'),assert=require('node:assert'),fs=require('node:fs'),out=[];
function result(f){try{return ['value',f()]}catch(e){return ['error',e.name,e.code??null,e.message]}}
for(const input of [undefined,null,1,true,{},[],Symbol('x')])out.push(result(()=>fileURLToPath(input)));
for(const input of ['file:///tmp/a%20b','file://localhost/tmp/a','file://host/tmp','https://example.org/','file:///a%2fb','file:///a%5cb','file:///%FF','file:///%ZZ','file:///C:/foo','file://xn--bcher-kva/share'])for(const windows of [false,true,null])out.push([input,windows,result(()=>fileURLToPath(input,{windows}))]);
for(const input of [new URL('file:///a%2Fb'),{href:'file:///',protocol:'file:',hostname:'',pathname:'/a%2Fb'}])assert.throws(()=>fileURLToPath(input),e=>{assert.strictEqual(e.input,input);const d=Object.getOwnPropertyDescriptor(e,'input');assert.deepStrictEqual([d.writable,d.enumerable,d.configurable],[true,true,true]);out.push([String(e),Reflect.ownKeys(e).filter(k=>k!=='stack')]);return true});
const trace=[],u={};for(const [name,value] of Object.entries({href:'file:///',protocol:'file:',auth:undefined,path:undefined,hostname:'',pathname:'/tmp/a%20b'}))Object.defineProperty(u,name,{get(){trace.push(name);return value}});
const options={get windows(){trace.push('windows');return false}};assert.strictEqual(fileURLToPath(u,options),'/tmp/a b');out.push(['order',trace]);
const marker={};assert.throws(()=>fileURLToPath(null,{get windows(){throw marker}}),e=>e===marker);
for(const name of ['href','protocol','auth','path','hostname','pathname']){const u=new URL('file:///');Object.defineProperty(u,name,{get(){throw marker}});assert.throws(()=>fileURLToPath(u),e=>e===marker);assert.throws(()=>fs.statSync(u),e=>e===marker);}
{const pathname={length:0,toString(){return '/object-path'}},u={href:'file:///',protocol:'file:',hostname:'',pathname};assert.strictEqual(fileURLToPath(u),pathname);}
{const pathname='\ud800',u={href:'file:///',protocol:'file:',hostname:'',pathname};assert.strictEqual(fileURLToPath(u),pathname);}
const originalURL=globalThis.URL,originalIncludes=String.prototype.includes,originalDecode=globalThis.decodeURIComponent;
try{globalThis.URL=function(){throw marker};String.prototype.includes=function(){throw marker};globalThis.decodeURIComponent=function(){throw marker};assert.strictEqual(fileURLToPath('file:///tmp/a%20b'),'/tmp/a b');}finally{globalThis.URL=originalURL;String.prototype.includes=originalIncludes;globalThis.decodeURIComponent=originalDecode;}
console.log(JSON.stringify(out));
"#,
    );
}

#[test]
fn file_url_byte_conversion_preserves_raw_paths_forgiving_escapes_and_hooks() {
    compare_node_stream_source(
        r#"
const url=require('node:url'),assert=require('node:assert'),B=Buffer,out=[];
function result(f){try{const b=f();assert(B.isBuffer(b));return ['bytes',Array.from(b)]}catch(e){return ['error',e.name,e.code??null,e.message]}}
for(const path of ['file:///tmp/a%20b','file:///%82%A0%82%A2','file:///a%2Fb','file:///a%5Cb','file:///%ZZ%2%','file:///C:/%FF%2F%5C','file://xn--bcher-kva/share%FF','https://example.org/'])for(const windows of [false,true,null])out.push([path,windows,result(()=>url.fileURLToPathBuffer(path,{windows}))]);
const trace=[],u={};for(const [name,value] of Object.entries({href:'file:///',protocol:'file:',auth:undefined,path:undefined,hostname:'',pathname:'/a%FF%2Fb'}))Object.defineProperty(u,name,{get(){trace.push(name);return value}});out.push(result(()=>url.fileURLToPathBuffer(u,{get windows(){trace.push('windows');return false}})),trace);
for(const path of ['https://example.org/','file://remote/']){try{url.fileURLToPath(path)}catch(e){out.push([String(e),Reflect.ownKeys(e).filter(k=>k!=='stack')])}}
const marker={};assert.throws(()=>url.fileURLToPathBuffer(null,{get windows(){throw marker}}),e=>e===marker);
for(const name of ['href','protocol','auth','path','hostname','pathname']){const u=new URL('file:///');Object.defineProperty(u,name,{get(){throw marker}});assert.throws(()=>url.fileURLToPathBuffer(u),e=>e===marker);}
const originalFrom=Buffer.from,originalGlobal=globalThis.Buffer,calls=[];
try{Buffer.from=function(...args){calls.push([typeof args[0],args[0] instanceof ArrayBuffer,args.length,args[1]??null,args[2]??null]);return Reflect.apply(originalFrom,this,args)};globalThis.Buffer=function(){throw marker};out.push(result(()=>url.fileURLToPathBuffer('file:///tmp/a%FF',{windows:false})));}finally{globalThis.Buffer=originalGlobal;Buffer.from=originalFrom;}
out.push(calls);console.log(JSON.stringify(out));
"#,
    );
}

#[cfg(unix)]
#[test]
fn filesystem_metadata_paths_preserve_bytes_validation_and_option_getter_order() {
    use std::os::unix::ffi::OsStringExt;
    let directory = tempfile::tempdir().unwrap();
    std::fs::write(
        directory
            .path()
            .join(std::ffi::OsString::from_vec(vec![0xff])),
        b"raw",
    )
    .unwrap();
    std::fs::write(directory.path().join("x"), b"xxx").unwrap();
    std::fs::write(directory.path().join("y"), b"yyyyyyy").unwrap();
    let source = format!(
        "const directory={:?};\n",
        directory.path().to_str().unwrap()
    ) + r#"
const fs=require('node:fs'),assert=require('node:assert'),out=[];
for(const detached of [false,true]){const b=new ArrayBuffer(8,{maxByteLength:16}),v=new Uint8Array(b,4,2);if(detached)b.transfer();else b.resize(2);for(const method of ['statSync','lstatSync','statfsSync']){try{fs[method](v);assert.fail('accepted unavailable backing bytes')}catch(e){assert(e instanceof TypeError);out.push([method,detached,e.name,e.message,e.code??null]);}}}
const raw=Buffer.concat([Buffer.from(directory+'/'),Buffer.from([255])]);
const rawLength=raw.length;raw.toString=raw.includes=()=>{throw 'public-conversion'};for(const key of ['length','byteLength','byteOffset','buffer'])Object.defineProperty(raw,key,{get(){throw 'public-view-metadata'}});
for(const method of ['statSync','lstatSync','statfsSync']){
 const b=new Uint8Array(rawLength+2);b.set(raw,1);const view=b.subarray(1,-1);
 for(const path of [raw,view]){const value=fs[method](path);assert(value);if(method!=='statfsSync')assert.strictEqual(value.size,3);out.push([method,typeof value.size,typeof value.bsize]);}
 for(const path of ['a\0b',Buffer.from([97,0,98]),new Uint8Array([97,0,98]),new Uint8ClampedArray([47]),new Int8Array([47]),new DataView(new ArrayBuffer(1)),{},null,undefined]){
  try{fs[method](path);assert.fail('accepted invalid path')}catch(e){assert(e instanceof TypeError);out.push([method,e.name,e.code,e.message,Reflect.ownKeys(e).filter(k=>k!=='stack')]);}
 }
 try{fs[method]('')}catch(e){out.push([method,e.code,e.syscall,e.path,e.message,Reflect.ownKeys(e).filter(k=>k!=='stack')]);}
 const path=Buffer.from(directory+'/x'),trace=[];
 const options={get bigint(){trace.push('bigint');path[path.length-1]=121;return false},get throwIfNoEntry(){trace.push('throwIfNoEntry');return true}};
 const stats=fs[method](path,options);if(method!=='statfsSync')assert.strictEqual(stats.size,7);out.push([method,trace]);
}
for(const method of ['statSync','lstatSync'])for(const path of ['',directory+'/missing',directory+'/x/missing']){
 try{out.push([method,path.endsWith('/x/missing')?'not-directory':path?'missing':'empty',fs[method](path,{throwIfNoEntry:false})===undefined])}catch(e){out.push([method,'not-directory',e.code,e.syscall]);}
}
console.log(JSON.stringify(out));
"#;
    compare_node_stream_source(&source);
}

#[cfg(target_os = "linux")]
#[test]
fn filesystem_metadata_relative_paths_follow_directory_identity_after_rename_and_unlink() {
    compare_node_stream_source(
        r#"
const fs=require('node:fs'),os=require('node:os'),path=require('node:path'),assert=require('node:assert');
const original=process.cwd(),base=fs.mkdtempSync(path.join(os.tmpdir(),'quench-metadata-cwd-')),old=path.join(base,'old'),renamed=path.join(base,'renamed');
try{fs.mkdirSync(old);fs.writeFileSync(path.join(old,'x'),'data');process.chdir(old);fs.renameSync(old,renamed);assert.strictEqual(fs.statSync('x').size,4);assert.strictEqual(fs.lstatSync('x').size,4);assert(fs.statfsSync('.'));fs.unlinkSync(path.join(renamed,'x'));fs.rmdirSync(renamed);assert(fs.statSync('.').isDirectory());assert(fs.lstatSync('.').isDirectory());assert(fs.statfsSync('.'));console.log('renamed and unlinked directory identity');}finally{process.chdir(original);fs.rmSync(base,{recursive:true,force:true});}
"#,
    );
}

#[test]
fn filesystem_statfs_results_share_node_constructor_prototypes_and_field_descriptors() {
    compare_node_stream_source(
        r#"
const fs=require('node:fs'),assert=require('node:assert'),out=[];
const numeric=fs.statfsSync('/'),big=fs.statfsSync('/',{bigint:true}),C=numeric.constructor;
assert.strictEqual(C,big.constructor);assert.strictEqual(C.name,'StatFs');assert.strictEqual(C.length,8);
assert.strictEqual(Object.getPrototypeOf(numeric),C.prototype);assert.strictEqual(Object.getPrototypeOf(big),C.prototype);
for(const value of [numeric,big]){out.push([value.constructor.name,Reflect.ownKeys(Object.getPrototypeOf(value)),Object.entries(Object.getOwnPropertyDescriptors(value)).map(([k,d])=>[k,typeof d.value,d.writable,d.enumerable,d.configurable])]);}
const made=new C(1,2,3,4,5,6,7,8);out.push(Object.entries(made));assert.throws(()=>C(),TypeError);
C.prototype.marker='shared-statfs';assert.strictEqual(fs.statfsSync('/').marker,'shared-statfs');delete C.prototype.marker;
const marker={},seen=[];Object.defineProperty(C.prototype,'blocks',{configurable:true,set(value){seen.push(typeof value);throw marker}});for(const bigint of [false,true])assert.throws(()=>fs.statfsSync('/',{bigint}),e=>e===marker);delete C.prototype.blocks;out.push(seen);
const callback=new Promise(resolve=>fs.statfs('/',(error,value)=>{assert.strictEqual(error,null);assert.strictEqual(value.constructor,C);resolve(['callback',value.constructor.name]);}));
const promise=fs.promises.statfs('/',{bigint:true}).then(value=>{assert.strictEqual(value.constructor,C);assert.strictEqual(typeof value.blocks,'bigint');return ['promise',value.constructor.name]});
Promise.all([callback,promise]).then(results=>{out.push(...results);console.log(JSON.stringify(out));});
"#,
    );
}

#[test]
fn application_fs_utility_names_do_not_adopt_node_library_types_or_state() {
    compare_node_stream_source(
        r#"
const fs=require('node:fs'),os=require('node:os'),path=require('node:path'),assert=require('node:assert'),out=[];
const dir=fs.mkdtempSync(path.join(os.tmpdir(),'quench-fs-library-identity-'));
try{
 let C;
 for(const phase of ['before','after']){
  const root=path.join(dir,phase,'internal/fs');fs.mkdirSync(root,{recursive:true});const file=path.join(root,'utils.js');
  fs.writeFileSync(file,`module.exports={applicationValue:17,get BigIntStats(){throw Error('application getter')},get getStatFsFromBinding(){throw Error('application getter')},get vfsState(){throw Error('application getter')}};`);
  const value=require(file);assert.strictEqual(value.applicationValue,17);
  const stats=fs.statSync(dir,{bigint:true}),statfs=fs.statfsSync('/');assert.strictEqual(typeof stats.size,'bigint');assert.strictEqual(statfs.constructor.name,'StatFs');
  if(C)assert.strictEqual(statfs.constructor,C);C=statfs.constructor;out.push([phase,value.applicationValue,typeof stats.size,C.name]);
 }
}finally{fs.rmSync(dir,{recursive:true,force:true});}
console.log(JSON.stringify(out));
"#,
    );
}

#[test]
fn file_url_module_imports_share_plain_aliases_and_preserve_query_identity() {
    let directory = tempfile::tempdir().unwrap();
    std::fs::write(
        directory.path().join("sibling.mjs"),
        "globalThis.siblingLoads=(globalThis.siblingLoads||0)+1;export const sibling={};",
    )
    .unwrap();
    let dependency = directory.path().join("module # ü.mjs");
    std::fs::write(&dependency,"import {sibling} from './sibling.mjs';export {sibling};export const id=globalThis.moduleLoads=(globalThis.moduleLoads||0)+1;export let live=1;export function increment(){live++}export const url=import.meta.url;").unwrap();
    let url = url::Url::from_file_path(&dependency).unwrap().to_string();
    let entry = directory.path().join("entry.mjs");
    std::fs::write(
        &entry,
        format!(
            r#"
import * as first from {literal};
import assert from 'node:assert/strict';
const base={literal};
const same=await import(base);
assert.strictEqual(first,same);
const relative=await import('./module%20%23%20%C3%BC.mjs');
assert.strictEqual(first,relative);
assert.strictEqual(first,await import(base.replace('file:','FILE:')));
same.increment();assert.strictEqual(first.live,2);
const suffixes=['?x=one','?x=two','?x=/../one','?x=/one','#part','#other','?','#'];
const out=[];
for(const suffix of suffixes){{
 const variant=await import(base+suffix);
 if(suffix==='?'||suffix==='#'){{assert.strictEqual(variant,first);continue;}}
 assert.notStrictEqual(variant,first);
 assert.strictEqual(variant,await import(base+suffix));
 assert.strictEqual(variant.sibling,first.sibling);
 assert.strictEqual(variant.url,base+suffix);
 out.push([suffix,variant.id,variant.live]);
}}
for(const [input,canonical] of [['?x=one#','?x=one'],['?#part','#part']]){{
 assert.strictEqual(await import(base+input),await import(base+canonical));
}}
assert.strictEqual(globalThis.siblingLoads,1);
assert.strictEqual(globalThis.moduleLoads,7);
console.log(JSON.stringify({{out,firstId:first.id,firstLive:first.live}}));
"#,
            literal = serde_json::to_string(&url).unwrap()
        ),
    )
    .unwrap();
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
    }
    assert_eq!(observations[0].stdout, observations[1].stdout);
}

#[test]
fn fs_glob_uses_original_policy_and_real_dirent_types_across_all_three_apis() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-fs-original-glob-policy.js"),
        &[],
    );
}

#[test]
fn filesystem_glob_policy_defers_promises_dependencies_and_preserves_data_descriptors() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-fs-promises-glob-lazy-policy.js"),
        &["--expose-internals", "--no-warnings"],
    );
}

#[test]
fn filesystem_readdir_sync_uses_sdk_policy_with_raw_names_and_recursive_native_layout() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-fs-readdir-sdk-policy.js"),
        &["--expose-internals", "--no-warnings"],
    );
}

#[test]
fn fs_internal_module_stat_follows_links_returns_errno_and_resolves_node_cwd() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-fs-internal-module-stat.js"),
        &["--expose-internals", "--no-warnings"],
    );
}
