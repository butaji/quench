//! Node child-process conformance tests: crypto jobs.

use super::*;

#[test]
fn global_crypto_is_lazy_and_random_values_preserve_views() {
    compare_node_stream_source(
        r#"
const assert=require('assert');
const descriptor=Object.getOwnPropertyDescriptor(globalThis,'crypto');
console.log(JSON.stringify([descriptor.enumerable,descriptor.configurable,typeof descriptor.get,descriptor.get.name,descriptor.get.length,descriptor.set]));
const cryptoObject=globalThis.crypto;
assert.strictEqual(cryptoObject,require('crypto').webcrypto);
const values=new Uint8Array(12), slice=values.subarray(3,9);
assert.strictEqual(cryptoObject.getRandomValues(slice),slice);
assert.strictEqual(values[0],0);assert.strictEqual(values[11],0);
for(const value of [new Float32Array(1),new DataView(new ArrayBuffer(1)),new Uint8Array(65537)]) {
  try{cryptoObject.getRandomValues(value);assert.fail('accepted invalid view');}
  catch(error){console.log(error.name);}
}
const method=cryptoObject.getRandomValues;
assert.throws(()=>method(new Uint8Array(1)), {code:'ERR_INVALID_THIS'});
console.log('random-views');
"#,
    );
}

#[test]
fn native_internal_key_filters_and_raw_engine_binding_match_node() {
    const SOURCE: &str = r#"
const {internalBinding}=require('internal/test/binding');const u=internalBinding('util'),c=internalBinding('crypto');
const fs=require('fs'),fc=internalBinding('constants').fs,fd=Object.getOwnPropertyDescriptor(fs,'constants');
console.log(JSON.stringify(['fs-constants',fs.constants===fc,[fd.writable,fd.enumerable,fd.configurable],['UNKNOWN','FILE','DIR','LINK','FIFO','SOCKET','CHAR','BLOCK'].map(k=>[k,Object.getOwnPropertyDescriptor(fc,'UV_DIRENT_'+k)])]));
console.log(JSON.stringify([c.setEngine.name,c.setEngine.length,u.getOwnNonIndexProperties.name,u.getOwnNonIndexProperties.length,u===internalBinding('util'),Object.entries(u.constants)]));
for(const flags of [0,1,65535])console.log(JSON.stringify(['dynamic',flags,c.setEngine('dynamic',flags)]));
const a=[1,2];a.extra=3;Object.defineProperty(a,'hidden',{value:4});a[Symbol('x')]=5;a['01']=6;a['4294967295']=7;
const o={data:1};Object.defineProperties(o,{get:{get(){throw Error('getter invoked')},enumerable:true,configurable:true},set:{set(v){},enumerable:true,configurable:true},both:{get(){throw Error('getter invoked')},set(v){},enumerable:true,configurable:true},fixed:{value:2,enumerable:true}});
for(const object of [a,o,new Uint8Array(3),Object.create(null)])for(const flags of [0,1,2,3,4,8,16,17,31])console.log(JSON.stringify([flags,u.getOwnNonIndexProperties(object,flags).map(k=>typeof k==='symbol'?String(k):k)]));
for(const flags of [0,1,2,3,4,8,16,17,31]){const trace=[];const p=new Proxy({a:1},{ownKeys(){trace.push('keys');return ['a','ghost','0']},getOwnPropertyDescriptor(t,k){trace.push('desc:'+k);return Object.getOwnPropertyDescriptor(t,k)}});console.log(JSON.stringify([flags,u.getOwnNonIndexProperties(p,flags),trace]));}
"#;
    let observations = ["node", env!("CARGO_BIN_EXE_run-parallel")].map(|executable| {
        let mut command = Command::new(executable);
        command.args(["--no-warnings", "--expose-internals", "-e", SOURCE]);
        if executable != "node" {
            command.env(quench::shared_run::CHILD_RUNNER_ENV, "1");
        }
        quench_node_test::case_process::observe_command(command, Duration::from_secs(10)).unwrap()
    });
    for observation in &observations {
        assert!(!observation.timed_out);
        assert_eq!(
            observation.exit_code,
            Some(0),
            "{}",
            String::from_utf8_lossy(&observation.stderr)
        );
        assert!(
            observation.stderr.is_empty(),
            "{}",
            String::from_utf8_lossy(&observation.stderr)
        );
    }
    assert_eq!(
        String::from_utf8_lossy(&observations[0].stdout),
        String::from_utf8_lossy(&observations[1].stdout)
    );
}

#[test]
fn global_crypto_is_installed_before_commonjs_entry_and_preloads() {
    let directory = tempfile::tempdir().unwrap();
    let source = r#"const descriptor=Object.getOwnPropertyDescriptor(globalThis,'crypto');
console.log(JSON.stringify([typeof globalThis.crypto,descriptor.enumerable,descriptor.configurable,typeof descriptor.get,globalThis.crypto===require('crypto').webcrypto]));"#;
    std::fs::write(directory.path().join("preload.cjs"), source).unwrap();
    std::fs::write(directory.path().join("entry.cjs"), source).unwrap();
    for arguments in [
        vec!["entry.cjs"],
        vec!["--require", "./preload.cjs", "entry.cjs"],
    ] {
        let observations = ["node", env!("CARGO_BIN_EXE_run-parallel")].map(|executable| {
            let mut command = Command::new(executable);
            command.current_dir(directory.path()).args(&arguments);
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
        assert_eq!(observations[0].stdout, observations[1].stdout);
    }
}

#[test]
fn native_builtin_setup_preserves_regexp_and_crypto_uses_canonical_streams() {
    compare_node_stream_source(
        r#"
const state=()=>[RegExp.input,RegExp.lastMatch,RegExp.lastParen,RegExp.leftContext,RegExp.rightContext,RegExp.$1,RegExp.$2,RegExp.$9];
/(before)-(after)/.exec('leftbefore-afterright');RegExp.input='caller input';const before=JSON.stringify(state());
const crypto=require('crypto');const after=JSON.stringify(state());
const stream=require('stream');const promises=require('stream/promises');
console.log(before===after,stream.promises===promises,stream.Stream===stream);
const hash=crypto.createHash('sha256');console.log(hash instanceof stream.Transform);
hash.on('data',chunk=>console.log(chunk.toString('hex')));hash.end('abc');
"#,
    );
}

#[test]
fn native_key_slots_preserve_material_comparison_and_reject_spoofed_brands() {
    compare_node_stream_source(include_str!("../../node-tests/test-native-key-slots.js"));
}

#[test]
fn crypto_hash_handle_symbols_are_private_canonical_and_not_public_registry_keys() {
    compare_node_source_with_args(
        r#"
const assert=require('node:assert'),crypto=require('node:crypto'),utility=require('internal/crypto/util'),key=utility.kHandle;
assert.strictEqual(key.description,'kHandle');assert.strictEqual(Symbol.keyFor(key),undefined);
const first=crypto.createHash('sha256');assert(Object.getOwnPropertySymbols(first).includes(key));
const replacement=Symbol('replacement');utility.kHandle=replacement;
try {
 const second=crypto.createHash('sha256');assert(Object.getOwnPropertySymbols(second).includes(key));assert(!Object.getOwnPropertySymbols(second).includes(replacement));
 assert.strictEqual(first.update('abc').digest('hex'),second.update('abc').digest('hex'));
 console.log(key.description,Symbol.keyFor(key)===undefined,first instanceof crypto.Hash);
}finally{utility.kHandle=key;}
"#,
        &["--expose-internals"],
    );
}

#[test]
fn native_sdk_webcrypto_owns_public_namespace_and_real_import_generate_key_lifecycle() {
    compare_node_file_source_with_args(
        include_str!("../../node-tests/test-crypto-native-sdk-public-key-lifecycle.js"),
        &["--no-warnings", "--expose-internals"],
    );
}

#[test]
fn native_sdk_webcrypto_initializes_cold_global_and_preserves_random_policy() {
    compare_node_file_source_with_args(
        include_str!("../../node-tests/test-crypto-native-sdk-cold-global-random.js"),
        &["--no-warnings", "--expose-internals"],
    );
}

#[test]
fn crypto_original_sdk_hash_hmac_state_copy_and_errors() {
    compare_node_file_source_with_args(
        include_str!("../../node-tests/test-crypto-native-stateful-sdk-hash.js"),
        &["--no-warnings", "--expose-internals"],
    );
}

#[test]
fn crypto_original_sdk_hkdf_uses_native_provider_jobs_and_async_context() {
    compare_node_file_source_with_args(
        include_str!("../../node-tests/test-crypto-native-sdk-hkdf.js"),
        &["--no-warnings", "--expose-internals"],
    );
}

#[test]
fn crypto_native_jobs_resolve_legacy_provider_at_execution() {
    compare_node_file_source_with_args(
        include_str!("../../node-tests/test-crypto-native-digest-provider-transitions.js"),
        &["--no-warnings", "--expose-internals"],
    );
}

#[test]
fn crypto_original_sdk_pbkdf2_uses_provider_jobs_and_async_context() {
    compare_node_file_source_with_args(
        include_str!("../../node-tests/test-crypto-native-sdk-pbkdf2.js"),
        &["--no-warnings", "--expose-internals"],
    );
}

#[test]
fn crypto_original_sdk_key_family_owns_provider_keys_and_signature_jobs() {
    compare_node_file_source_with_args(
        include_str!("../../node-tests/test-crypto-native-sdk-key-family.js"),
        &["--no-warnings", "--expose-internals"],
    );
}

#[test]
fn crypto_native_sdk_domains_preserve_callback_resource_and_error_identity() {
    compare_node_file_source_with_args(
        include_str!("../../node-tests/test-crypto-native-sdk-domains.js"),
        &["--no-warnings", "--expose-internals"],
    );
}
