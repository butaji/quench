//! Node child-process conformance tests: tls contexts.

use super::*;

#[test]
fn tls_context_material_uses_real_crl_and_pkcs12_parsers() {
    use openssl::{
        asn1::Asn1Time,
        hash::MessageDigest,
        pkcs12::Pkcs12,
        pkey::PKey,
        rsa::Rsa,
        x509::{X509, X509NameBuilder},
    };
    let key = PKey::from_rsa(Rsa::generate(2048).unwrap()).unwrap();
    let mut name = X509NameBuilder::new().unwrap();
    name.append_entry_by_text("CN", "quench-parser-oracle")
        .unwrap();
    let name = name.build();
    let mut certificate = X509::builder().unwrap();
    certificate.set_version(2).unwrap();
    certificate.set_subject_name(&name).unwrap();
    certificate.set_issuer_name(&name).unwrap();
    certificate.set_pubkey(&key).unwrap();
    certificate
        .set_not_before(&Asn1Time::days_from_now(0).unwrap())
        .unwrap();
    certificate
        .set_not_after(&Asn1Time::days_from_now(1).unwrap())
        .unwrap();
    certificate.sign(&key, MessageDigest::sha256()).unwrap();
    let certificate = certificate.build();
    let mut archive = Pkcs12::builder();
    archive.pkey(&key).cert(&certificate);
    let archive = archive
        .build2("distinct-generated-password")
        .unwrap()
        .to_der()
        .unwrap();
    let mut no_key = Pkcs12::builder();
    no_key.cert(&certificate);
    let no_key = no_key
        .build2("distinct-generated-password")
        .unwrap()
        .to_der()
        .unwrap();
    let hex = |bytes: &[u8]| {
        bytes
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>()
    };
    let crl = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/node/test/fixtures/keys/ca2-crl.pem");
    const SOURCE: &str = r#"
const assert=require('assert'),tls=require('tls'),fs=require('fs'),result=[];
const pfx=Buffer.from(ARCHIVE_HEX,'hex'),noKey=Buffer.from(NO_KEY_HEX,'hex'),crl=fs.readFileSync(CRL_PATH),passphrase='distinct-generated-password';
assert.strictEqual(tls.createSecureContext.length,1);
for(const options of [undefined,null,false,0,'',{}, {crl}, {crl:crl.toString()}, {crl:[crl,crl]}, {pfx,passphrase}, {pfx:new Uint8Array(pfx),passphrase}, {pfx:[{buf:pfx,passphrase}],passphrase:'wrong'}]) { assert(tls.createSecureContext(options).context);result.push('ok'); }
for(const options of [1,'x',[],{crl:''},{crl:'arbitrary malformed revocation data'},{crl:Buffer.from('invalid pem')},{crl:3},{pfx:3},{pfx:''},{pfx:Buffer.alloc(0)},{pfx:Buffer.from('different malformed archive')},{pfx},{pfx,passphrase:'wrong'},{pfx:noKey,passphrase}]){
 try{tls.createSecureContext(options);assert.fail('expected parser rejection')}catch(error){result.push([error.name,error.code,error.message,'opensslErrorStack' in error]);}
}
console.log(JSON.stringify(result));
"#;
    let source = SOURCE
        .replace(
            "ARCHIVE_HEX",
            &serde_json::to_string(&hex(&archive)).unwrap(),
        )
        .replace("NO_KEY_HEX", &serde_json::to_string(&hex(&no_key)).unwrap())
        .replace("CRL_PATH", &serde_json::to_string(&crl).unwrap());
    let observations = ["node", env!("CARGO_BIN_EXE_run-parallel")].map(|executable| {
        let mut command = Command::new(executable);
        command.args(["-e", &source]);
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
fn native_tls_context_versions_constructors_and_weak_gc_match_node() {
    const SOURCE: &str = r#"
const tls=require('tls'),assert=require('assert');
console.log(JSON.stringify([tls.SecureContext.name,tls.SecureContext.length,tls.createSecureContext.name,tls.createSecureContext.length]));
for(const options of [undefined,{minVersion:'TLSv1',maxVersion:'TLSv1.2'},{minVersion:'TLSv1.3',maxVersion:'TLSv1.3'},{secureProtocol:'TLS_method'},{secureProtocol:'SSLv23_method'},{secureProtocol:'TLSv1_1_client_method'}]){
 const context=tls.createSecureContext(options);assert(context instanceof tls.SecureContext);assert(!(context.context instanceof tls.SecureContext));global.gc();console.log(JSON.stringify([Object.keys(context),context.context.constructor.name,context.context.getMinProto(),context.context.getMaxProto(),context.context.getCertificate()]));
}
const plain=tls.SecureContext(),plainMinimum=plain.context.getMinProto();assert(plain instanceof tls.SecureContext);const receiver=Object.create(tls.SecureContext.prototype);assert.strictEqual(tls.SecureContext.call(receiver),undefined);console.log(receiver.context.getMinProto(),receiver.context.getMaxProto());
const before=tls.DEFAULT_MIN_VERSION;tls.DEFAULT_MIN_VERSION='TLSv1.1';console.log(tls.createSecureContext().context.getMinProto());tls.DEFAULT_MIN_VERSION=before;
for(let i=0;i<100;i++)tls.createSecureContext();global.gc();console.log('contexts-survive-gc');
process.on('exit',()=>{assert.strictEqual(plain.context.getMinProto(),plainMinimum);assert.strictEqual(tls.createSecureContext().context.getCertificate(),null);console.log('exit-contexts-survive');});
"#;
    let observations = ["node", env!("CARGO_BIN_EXE_run-parallel")].map(|executable| {
        let mut command = Command::new(executable);
        command.args(["--expose-gc", "-e", SOURCE]);
        if executable != "node" {
            command.env(quench::shared_run::CHILD_RUNNER_ENV, "1");
        }
        quench_node_test::case_process::observe_command(command, Duration::from_secs(15)).unwrap()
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
    assert_eq!(observations[0].stdout, observations[1].stdout);
}

#[test]
fn native_tls_context_protocol_options_errors_match_node() {
    compare_node_stream_source(
        r#"
const tls=require('tls');const forms=[{},1,[],{secureProtocol:'TLS_method\0suffix'},{ciphers:'DEFAULT\0suffix'},{ecdhCurve:'auto\0suffix'},{sigalgs:'bad'},{minVersion:'bad'},{maxVersion:'bad'},{secureProtocol:'bad'},{secureProtocol:'SSLv2_method'},{secureProtocol:'SSLv3_client_method'},{secureProtocol:'TLS_method',minVersion:'TLSv1.2'},{secureOptions:1.5},{secureOptions:Infinity},{secureOptions:'4'},{honorCipherOrder:true,secureOptions:'4'},{sessionTimeout:-1},{sessionTimeout:1.5},{sessionTimeout:'2'},{sigalgs:''},{sigalgs:1},{ecdhCurve:1},{ca:1},{cert:1},{key:1},{key:['bad'],passphrase:1},{certificateCompression:'zlib'},{certificateCompression:['bad']},{certificateCompression:['zlib','brotli','zstd','zlib']},{ticketKeys:1},{ticketKeys:Buffer.alloc(47)}];
for(const options of forms)try{const context=tls.createSecureContext(options);console.log(JSON.stringify(['ok',context.context.getMinProto(),context.context.getMaxProto()]));}catch(e){console.log(JSON.stringify([e.name,e.code,e.message,Object.keys(e),e.constructor.name]));}
"#,
    );
}

#[test]
fn native_tls_context_option_getter_and_native_method_hook_order_match_node() {
    compare_node_stream_source(
        r#"
const tls=require('tls'),assert=require('assert'),log=[];const options={};
for(const name of ['honorCipherOrder','minVersion','maxVersion','secureProtocol','secureOptions','allowPartialTrustChain','ca','cert','certificateCompression','ciphers','clientCertEngine','crl','dhparam','ecdhCurve','key','passphrase','pfx','privateKeyIdentifier','privateKeyEngine','sessionIdContext','sessionTimeout','sigalgs','ticketKeys'])Object.defineProperty(options,name,{get(){log.push(name);return undefined;}});
tls.createSecureContext(options);console.log(JSON.stringify(log));
const proto=Object.getPrototypeOf(tls.createSecureContext().context),originals={};for(const name of ['setCiphers','setCipherSuites','addRootCerts','setECDHCurve']){originals[name]=proto[name];proto[name]=function(...args){log.push(name);return originals[name].apply(this,args);};}log.length=0;tls.createSecureContext();console.log(JSON.stringify(log));for(const name of Object.keys(originals))proto[name]=originals[name];
const marker={};assert.throws(()=>tls.createSecureContext({get ca(){throw marker}}),e=>e===marker);console.log('original-getter-error');
"#,
    );
}

#[test]
fn native_tls_context_retains_real_certificate_material_and_view_offsets_match_node() {
    // Node's own fixture keys, read from the pinned checkout the oracle tests run against.
    let fixture_key = |name: &str| {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/node/test/fixtures/keys")
            .join(name);
        std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
    };
    let cert = fixture_key("agent1-cert.pem");
    let key = fixture_key("agent1-key.pem");
    let source = format!(
        r#"
const assert=require('assert'),tls=require('tls'),OriginalBuffer=Buffer,originalFrom=Buffer.from;
const cert={},key={};
OriginalBuffer.from=()=>{{throw new Error('public Buffer.from used')}};
globalThis.Buffer=()=>{{throw new Error('public Buffer used')}};
const held=tls.createSecureContext({{cert,key}});
const expected=held.context.getCertificate();
assert(OriginalBuffer.isBuffer(expected));
globalThis.Buffer=OriginalBuffer;OriginalBuffer.from=originalFrom;
process.on('exit',()=>{{assert.deepStrictEqual(held.context.getCertificate(),expected);console.log('exit-certificate-retained');}});
function view(text){{const bytes=Buffer.from(text);const prefix=Buffer.from('prefix');const padded=Buffer.concat([prefix,bytes,Buffer.from('suffix')]);return new DataView(padded.buffer,padded.byteOffset+prefix.length,bytes.length);}}
for(const options of [{{cert,key}},{{cert:[cert],key:[key]}},{{cert:view(cert),key:view(key)}},{{ca:cert,cert,key}}]){{const ctx=tls.createSecureContext(options);assert.deepStrictEqual(ctx.context.getCertificate(),expected);console.log(ctx.context.getCertificate().length);}}
const ctx=tls.createSecureContext();assert.strictEqual(ctx.context.getCertificate(),null);ctx.context.setCert(cert);assert.deepStrictEqual(ctx.context.getCertificate(),expected);console.log('retained-native-certificate');
"#,
        serde_json::to_string(&cert).unwrap(),
        serde_json::to_string(&key).unwrap()
    );
    compare_node_stream_source(&source);
}

#[test]
fn native_tls_context_engine_errors_and_shared_crypto_warning_match_node() {
    compare_node_stream_source(
        r#"
const tls=require('tls'),crypto=require('crypto'),warnings=[];
process.emitWarning=function(...args){warnings.push(args);};
for(const action of [()=>tls.createSecureContext({clientCertEngine:'quench_missing_engine'}),()=>tls.createSecureContext({privateKeyIdentifier:'key',privateKeyEngine:'quench_missing_engine'}),()=>crypto.setEngine('quench_missing_engine'),()=>crypto.setEngine('quench_missing_engine',false),()=>crypto.setEngine(1),()=>crypto.setEngine('quench_missing_engine','1'),()=>tls.createSecureContext({clientCertEngine:1}),()=>tls.createSecureContext({privateKeyIdentifier:1,privateKeyEngine:'x'}),()=>tls.createSecureContext({privateKeyIdentifier:'x',privateKeyEngine:1})])try{action();console.log('ok');}catch(e){console.log(JSON.stringify([e.name,e.code,e.message,Object.keys(e),e.opensslErrorStack]));}
console.log(JSON.stringify(warnings));
"#,
    );
}

#[test]
fn native_tls_context_internal_binding_constructor_snapshot_and_missing_engine_hooks_match_node() {
    const SOURCE: &str = r#"
const assert=require('assert'),warnings=[];process.emitWarning=function(...args){warnings.push(args);};
const {internalBinding}=require('internal/test/binding'),binding=internalBinding('crypto');assert.strictEqual(binding,internalBinding('crypto'));
const Native=binding.SecureContext;let creations=0;
binding.SecureContext=function(){creations++;const context=new Native();context.setClientCertEngine=undefined;context.setEngineKey=undefined;return context;};
const tls=require('tls');
for(const options of [{clientCertEngine:'x'},{privateKeyIdentifier:'key',privateKeyEngine:'x'}])try{tls.createSecureContext(options);}catch(e){console.log(JSON.stringify([e.name,e.code,e.message,Object.keys(e)]));}
binding.SecureContext=function(){throw new Error('late constructor read')};
console.log(tls.createSecureContext().context.getMinProto(),creations);console.log(JSON.stringify(warnings));
"#;
    let observations = ["node", env!("CARGO_BIN_EXE_run-parallel")].map(|executable| {
        let mut command = Command::new(executable);
        command.args(["--no-warnings", "--expose-internals", "-e", SOURCE]);
        if executable != "node" {
            command.env(quench::shared_run::CHILD_RUNNER_ENV, "1");
        }
        quench_node_test::case_process::observe_command(command, Duration::from_secs(15)).unwrap()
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
    assert_eq!(observations[0].stdout, observations[1].stdout);
}

#[test]
fn native_tls_bundled_roots_preserve_stable_trust_material_cache_metadata_and_intrinsic_hooks() {
    compare_node_stream_source(
        r#"
const tls=require('tls'),crypto=require('crypto');
const O=Object,A=Array,descriptor=O.getOwnPropertyDescriptor(tls,'rootCertificates'),getter=descriptor.get;
console.log(JSON.stringify([descriptor.enumerable,descriptor.configurable,descriptor.set,getter.name,getter.length,O.hasOwn(getter,'prototype')]));
globalThis.Array=function(){throw new Error('public Array used')};globalThis.Object=function(){throw new Error('public Object used')};
const roots=getter.call({});
console.log(JSON.stringify([A.isArray(roots),O.isFrozen(roots),roots===tls.rootCertificates,Reflect.construct(getter,[])===roots,roots.length,new Set(roots).size]));
globalThis.Array=A;globalThis.Object=O;
console.log(crypto.createHash('sha256').update(JSON.stringify(roots)).digest('hex'));
for(const change of [()=>{'use strict';roots[0]='changed'},()=>{'use strict';tls.rootCertificates=[]},()=>roots.push('changed')])try{change();console.log('unexpected mutation')}catch(e){console.log(e.name)}
"#,
    );
}

#[test]
fn native_tls_cipher_discovery_and_cached_copy_contract_match_node() {
    compare_node_stream_source(
        r#"
const tls=require('tls');const first=tls.getCiphers();console.log(JSON.stringify(first));
console.log(JSON.stringify([tls.getCiphers.name,tls.getCiphers.length,Object.hasOwn(tls.getCiphers,'prototype'),Object.getOwnPropertyDescriptor(tls,'getCiphers')]));
first.length=0;first.push('guest mutation');const next=tls.getCiphers();console.log(JSON.stringify([first===next,next.length,next.includes('guest mutation'),next.every(x=>x===x.toLowerCase())]));
try{Reflect.construct(tls.getCiphers,[]);}catch(e){console.log(e.name);}
globalThis.Array=function(){throw new Error('public Array used')};console.log(tls.getCiphers().length);
"#,
    );
}

#[test]
fn native_tls_hostname_authorization_values_errors_and_getter_order_match_node() {
    compare_node_stream_source(
        r#"
const tls=require('tls');
for(const [host,cert] of [
['a.example.com',{subject:{CN:'*.example.com'}}],['a.b.example.com',{subject:{CN:'*.example.com'}}],
['bücher.example.com',{subject:{CN:'xn--bcher-kva.example.com'}}],['a.com',{subject:{CN:'a.com'},subjectaltname:'DNS:b.com'}],
['127.0.0.1',{subjectaltname:'IP Address:127.0.0.1'}],['::1',{subjectaltname:'IP Address:0:0:0:0:0:0:0:1'}],
['a,com',{subjectaltname:'DNS:"a,com"'}],['a.com',{subjectaltname:'DNS:"unterminated'}],
[false,{subject:{CN:['a.com','b.com']}}],['a.com',{}]
])try{const e=tls.checkServerIdentity(host,cert);console.log(e?JSON.stringify([e.name,e.code,e.message,e.reason,e.host,e.cert===cert,Object.keys(e)]):'valid');}catch(e){console.log(JSON.stringify(['throw',e.name,e.code,e.message,Object.keys(e)]));}
const log=[];const host={valueOf(){log.push('host.valueOf');return 'a.com'},toString(){throw new Error('wrong string hint')}};
const cert={get subject(){log.push('subject');return {get CN(){log.push('CN');return 'a.com'}}},get subjectaltname(){log.push('alt');return ''}};
console.log(tls.checkServerIdentity(host,cert),JSON.stringify(log));
console.log(tls.checkServerIdentity.name,tls.checkServerIdentity.length,Object.hasOwn(tls.checkServerIdentity,'prototype'));
const hooks=[];const alt={includes(v){hooks.push(['includes',v]);return false},split(v){hooks.push(['split',v]);return {forEach(cb){hooks.push('forEach');cb('DNS:a.com')}}},toString(){throw new Error('unused alt coercion')}};
console.log(tls.checkServerIdentity('a.com',{subjectaltname:alt}),JSON.stringify(hooks));
console.log(tls.checkServerIdentity('A.COM',{subject:{CN:new String('a.com')}}));
try{tls.checkServerIdentity('a.com',{subject:{CN:123}})}catch(e){console.log('numeric CN',e.name)}
const originalReplace=String.prototype.replace,patterns=[],callbacks=[];
String.prototype.replace=function(pattern,replacer){patterns.push(pattern);if(typeof replacer==='function')callbacks.push(replacer);return originalReplace.call(this,pattern,replacer)};
try{for(let i=0;i<2;i++)tls.checkServerIdentity('A.COM',{subject:{CN:'a.com'}})}finally{String.prototype.replace=originalReplace}
console.log(JSON.stringify([patterns.length,new Set(patterns).size,callbacks.every(c=>c===callbacks[0]),callbacks.map(c=>[c.name,c.length,Object.hasOwn(c,'prototype')])])) ;
"#,
    );
}
