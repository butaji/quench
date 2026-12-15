//! Node child-process conformance tests: tls contexts.

use super::*;

fn hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>()
}

/// A self-signed certificate, once as a PKCS#12 archive with its key and once without one.
fn generated_pkcs12_archives() -> (Vec<u8>, Vec<u8>) {
    use openssl::{
        asn1::Asn1Time,
        hash::MessageDigest,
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
    (
        pkcs12_der(Some(&key), &certificate),
        pkcs12_der(None, &certificate),
    )
}

fn pkcs12_der(
    key: Option<&openssl::pkey::PKey<openssl::pkey::Private>>,
    certificate: &openssl::x509::X509,
) -> Vec<u8> {
    let mut archive = openssl::pkcs12::Pkcs12::builder();
    if let Some(key) = key {
        archive.pkey(key);
    }
    archive.cert(certificate);
    archive
        .build2("distinct-generated-password")
        .unwrap()
        .to_der()
        .unwrap()
}

#[test]
fn tls_context_material_uses_real_crl_and_pkcs12_parsers() {
    let (archive, no_key) = generated_pkcs12_archives();
    let crl = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/node/test/fixtures/keys/ca2-crl.pem");
    let source = child_source!("tls_context_material_uses_real_crl_and_pkcs12_parsers.js")
        .replace(
            "ARCHIVE_HEX",
            &serde_json::to_string(&hex(&archive)).unwrap(),
        )
        .replace("NO_KEY_HEX", &serde_json::to_string(&hex(&no_key)).unwrap())
        .replace("CRL_PATH", &serde_json::to_string(&crl).unwrap());
    compare_node_source(&source, &[], Duration::from_secs(5));
}
regression!(native_tls_context_versions_constructors_and_weak_gc_match_node);
regression!(native_tls_context_protocol_options_errors_match_node);
regression!(native_tls_context_option_getter_and_native_method_hook_order_match_node);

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
        child_source!("native_tls_context_retains_real_certificate_material_and_view_offsets_match_node.js"),
        serde_json::to_string(&cert).unwrap(),
        serde_json::to_string(&key).unwrap()
    );
    compare_node_source(&source, &[], Duration::from_secs(15));
}
regression!(native_tls_context_engine_errors_and_shared_crypto_warning_match_node);
regression!(native_tls_context_internal_binding_constructor_snapshot_and_missing_engine_hooks_match_node);
regression!(native_tls_bundled_roots_preserve_stable_trust_material_cache_metadata_and_intrinsic_hooks);
regression!(native_tls_cipher_discovery_and_cached_copy_contract_match_node);
regression!(native_tls_hostname_authorization_values_errors_and_getter_order_match_node);
