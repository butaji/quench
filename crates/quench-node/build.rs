//! Build configuration for Node host native integrations (OpenSSL and ICU).

/// The fields of OpenSSL 3's `OPENSSL_VERSION_NUMBER` (0xMNN00PP0).
const OPENSSL_MAJOR_SHIFT: u32 = 28;
const OPENSSL_MINOR_SHIFT: u32 = 20;
const OPENSSL_PATCH_SHIFT: u32 = 4;
const OPENSSL_FIELD_MASK: u64 = 0xff;
/// The radix of `DEP_OPENSSL_VERSION_NUMBER`, which the `openssl` build script writes in hexadecimal.
const OPENSSL_VERSION_RADIX: u32 = 16;
/// The first OpenSSL version number with the provider interface (OpenSSL 3.0.0).
const OPENSSL_PROVIDER_VERSION_NUMBER: u64 = 0x3000_0000;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    configure_openssl_version();
    configure_icu();
    configure_openssl_engine();
}

/// The linked OpenSSL's provider interface and its version, as `process.versions.openssl`.
fn configure_openssl_version() {
    println!("cargo:rustc-check-cfg=cfg(quench_openssl_provider)");
    println!("cargo:rerun-if-env-changed=DEP_OPENSSL_VERSION_NUMBER");
    let version_number = std::env::var("DEP_OPENSSL_VERSION_NUMBER")
        .ok()
        .and_then(|v| u64::from_str_radix(&v, OPENSSL_VERSION_RADIX).ok());
    let provider = version_number.is_some_and(|v| v >= OPENSSL_PROVIDER_VERSION_NUMBER);
    if provider {
        println!("cargo:rustc-cfg=quench_openssl_provider");
    }
    let version = version_number.map_or_else(String::new, |number| {
        format!(
            "{}.{}.{}",
            number >> OPENSSL_MAJOR_SHIFT,
            (number >> OPENSSL_MINOR_SHIFT) & OPENSSL_FIELD_MASK,
            (number >> OPENSSL_PATCH_SHIFT) & OPENSSL_FIELD_MASK
        )
    });
    println!("cargo:rustc-env=QUENCH_OPENSSL_VERSION={version}");
}

/// Whether the linked OpenSSL has an engine interface (`quench_openssl_engine`).
fn configure_openssl_engine() {
    println!("cargo:rustc-check-cfg=cfg(quench_openssl_engine)");
    println!("cargo:rerun-if-env-changed=DEP_OPENSSL_CONF");
    let configuration = std::env::var("DEP_OPENSSL_CONF").unwrap_or_default();
    let alternative = std::env::var_os("DEP_OPENSSL_BORINGSSL").is_some()
        || std::env::var_os("DEP_OPENSSL_AWSLC").is_some();
    if !alternative
        && !configuration
            .split(',')
            .any(|option| option == "OPENSSL_NO_ENGINE")
    {
        println!("cargo:rustc-cfg=quench_openssl_engine");
    }
}

/// Legacy TextDecoder mappings follow ICU, as Node does. Hosts without ICU
/// retain the portable Unicode and single-byte decoders.
fn configure_icu() {
    println!("cargo:rustc-check-cfg=cfg(quench_icu)");
    let Ok(library) = pkg_config::Config::new()
        .cargo_metadata(false)
        .probe("icu-uc")
    else {
        return;
    };
    let Some(major) = library
        .version
        .split('.')
        .next()
        .filter(|major| !major.is_empty() && major.bytes().all(|byte| byte.is_ascii_digit()))
    else {
        return;
    };
    println!("cargo:rustc-cfg=quench_icu");
    println!("cargo:rustc-env=QUENCH_ICU_MAJOR={major}");
    println!("cargo:rustc-env=QUENCH_ICU_VERSION={}", library.version);
    for directory in library.link_paths {
        println!("cargo:rustc-link-search=native={}", directory.display());
    }
    for name in library.libs {
        println!("cargo:rustc-link-lib={name}");
    }
}
