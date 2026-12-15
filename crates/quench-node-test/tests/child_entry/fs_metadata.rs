//! Node child-process conformance tests: fs metadata.

use super::*;
regression!(module_path_to_file_url_uses_guest_cwd_and_original_resolver_hooks);
regression!(posix_resolve_validates_only_consumed_paths_and_queries_cwd_lazily);
regression!(filesystem_relative_paths_follow_chdir_without_repository_aliases);
regression!(filesystem_metadata_file_urls_validate_scheme_host_and_encoded_separators);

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
regression!(file_url_conversion_observes_url_like_getters_options_and_primordials);
regression!(file_url_byte_conversion_preserves_raw_paths_forgiving_escapes_and_hooks);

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
regression!(filesystem_metadata_relative_paths_follow_directory_identity_after_rename_and_unlink);
regression!(filesystem_statfs_results_share_node_constructor_prototypes_and_field_descriptors);
regression!(application_fs_utility_names_do_not_adopt_node_library_types_or_state);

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
    std::fs::write(&entry, file_url_entry_source(&url)).unwrap();
    compare_node_command(
        |command| {
            command.arg(&entry);
        },
        Duration::from_secs(20),
    );
}

fn file_url_entry_source(url: &str) -> String {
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
        literal = serde_json::to_string(url).unwrap()
    )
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
