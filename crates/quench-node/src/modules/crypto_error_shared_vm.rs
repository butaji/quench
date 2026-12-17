//! OpenSSL error presentation shared by Node crypto and TLS operations.
use crate::modules::event_target_shared_vm::{Attrs, Key};
use crate::modules::host_members::define_data;
use quench_runtime::{NativeContext, RootId, RootedError};

// OpenSSL err.h library IDs and Node crypto_util.cc's public code prefixes.
const LIBRARY_CODES: &[(i32, &str)] = &[
    (2, "SYS"),
    (3, "BN"),
    (4, "RSA"),
    (5, "DH"),
    (6, "EVP"),
    (7, "BUF"),
    (8, "OBJ"),
    (9, "PEM"),
    (10, "DSA"),
    (11, "X509"),
    (13, "ASN1"),
    (14, "CONF"),
    (15, "CRYPTO"),
    (16, "EC"),
    (ERR_LIB_SSL, "SSL"),
    (32, "BIO"),
    (33, "PKCS7"),
    (34, "X509V3"),
    (35, "PKCS12"),
    (36, "RAND"),
    (37, "DSO"),
    (38, "ENGINE"),
    (39, "OCSP"),
    (40, "UI"),
    (41, "COMP"),
    (42, "ECDSA"),
    (43, "ECDH"),
    (44, "OSSL_STORE"),
    (45, "FIPS"),
    (46, "CMS"),
    (47, "TS"),
    (48, "HMAC"),
    (50, "CT"),
    (51, "ASYNC"),
    (52, "KDF"),
    (53, "SM2"),
    (128, "USER"),
];
const SETTER_MESSAGE_BYTES: usize = 128;
const STACK_MESSAGE_BYTES: usize = 256;
/// OpenSSL's SSL library, whose reasons Node codes as `ERR_SSL_*`.
const ERR_LIB_SSL: i32 = 20;
/// A received alert's reason is its description past this offset (`SSL_AD_REASON_OFFSET`).
const SSL_AD_REASON_OFFSET: i32 = 1000;
const SSL_AD_NO_APPLICATION_PROTOCOL: i32 = 120;
/// SSL reasons a linked OpenSSL may leave unnamed (3.0 lacks the no_application_protocol
/// alert's string) but Node's bundled OpenSSL names, by reason code.
const SSL_REASON_STRINGS: [(i32, &std::ffi::CStr); 1] = [(
    SSL_AD_REASON_OFFSET + SSL_AD_NO_APPLICATION_PROTOCOL,
    c"tlsv1 alert no application protocol",
)];

/// Give OpenSSL the reason strings it lacks, once, before any error is presented.
fn register_reason_strings() {
    static REGISTERED: std::sync::Once = std::sync::Once::new();
    REGISTERED.call_once(|| {
        // OpenSSL keeps the table for the process: it is leaked deliberately, ending in
        // the zero entry that terminates it.
        let table = SSL_REASON_STRINGS
            .iter()
            .map(|(reason, text)| openssl_sys::ERR_STRING_DATA {
                error: *reason as std::ffi::c_ulong,
                string: text.as_ptr(),
            })
            .chain(std::iter::once(openssl_sys::ERR_STRING_DATA {
                error: 0,
                string: std::ptr::null(),
            }))
            .collect::<Vec<_>>();
        let table = Box::leak(table.into_boxed_slice());
        unsafe {
            openssl_sys::ERR_load_strings(ERR_LIB_SSL, table.as_mut_ptr());
        }
    });
}

pub(crate) fn message(code: std::ffi::c_ulong, capacity: usize) -> String {
    register_reason_strings();
    let mut bytes = vec![0; capacity];
    unsafe {
        ERR_error_string_n(code, bytes.as_mut_ptr().cast(), bytes.len());
    }
    let end = bytes
        .iter()
        .position(|byte| *byte == 0)
        .unwrap_or(bytes.len());
    String::from_utf8_lossy(&bytes[..end]).into_owned()
}

fn put(
    context: &mut NativeContext<'_>,
    error: RootId,
    name: &str,
    value: RootId,
) -> Result<(), RootedError> {
    let key = context.string_rooted(name);
    if name == "library" {
        // Node assigns `library` directly, preserving inherited setters and
        // their exceptions. Other decorations, especially opensslErrorStack,
        // are defined as own data properties.
        context.set_property_rooted(error, key, value, error)?;
    } else {
        define_data(
            context,
            error,
            &[(Key::Rooted(key), value)],
            Attrs::ENUMERABLE,
        )?;
    }
    Ok(())
}

pub(crate) fn create(
    context: &mut NativeContext<'_>,
    stack: &openssl::error::ErrorStack,
    decorate: bool,
) -> Result<RootId, RootedError> {
    create_message(context, stack, decorate, None)
}

fn create_message(
    context: &mut NativeContext<'_>,
    stack: &openssl::error::ErrorStack,
    decorate: bool,
    custom: Option<&str>,
) -> Result<RootId, RootedError> {
    register_reason_strings();
    let first = stack.errors().first();
    let text = message_text(stack, decorate, custom);
    let error = context.error_rooted(&text)?;
    let skip = usize::from(custom.is_none());
    put_stack_entries(context, error, stack, skip)?;
    if let (true, Some(first)) = (decorate, first) {
        put_decoration(context, error, first)?;
    }
    Ok(error)
}

fn message_text(
    stack: &openssl::error::ErrorStack,
    decorate: bool,
    custom: Option<&str>,
) -> String {
    if let Some(custom) = custom {
        return custom.to_owned();
    }
    match stack.errors().first() {
        Some(first) => message(
            first.code(),
            if decorate {
                SETTER_MESSAGE_BYTES
            } else {
                STACK_MESSAGE_BYTES
            },
        ),
        None if decorate => message(0, SETTER_MESSAGE_BYTES),
        None => "ok".to_owned(),
    }
}

/// Sets `opensslErrorStack`, innermost first, when the stack has entries past `skip`.
fn put_stack_entries(
    context: &mut NativeContext<'_>,
    error: RootId,
    stack: &openssl::error::ErrorStack,
    skip: usize,
) -> Result<(), RootedError> {
    if stack.errors().len() > skip {
        let entries = stack.errors()[skip..]
            .iter()
            .rev()
            .map(|entry| context.string_rooted(&message(entry.code(), STACK_MESSAGE_BYTES)))
            .collect::<Vec<_>>();
        let entries = context.array_rooted(&entries)?;
        put(context, error, "opensslErrorStack", entries)?;
    }
    Ok(())
}

/// Sets the `library`, `reason` and `code` of the first error, when it names them.
fn put_decoration(
    context: &mut NativeContext<'_>,
    error: RootId,
    first: &openssl::error::Error,
) -> Result<(), RootedError> {
    if let Some(library) = first.library() {
        let library = context.string_rooted(library);
        put(context, error, "library", library)?;
    }
    if let Some(reason) = first.reason() {
        let value = context.string_rooted(reason);
        put(context, error, "reason", value)?;
        let value = context.string_rooted(&error_code(first.library_code(), reason));
        put(context, error, "code", value)?;
    }
    Ok(())
}

/// The `ERR_OSSL_*` code of a reason within its library.
fn error_code(library_code: i32, reason: &str) -> String {
    let library = LIBRARY_CODES
        .iter()
        .find(|(code, _)| *code == library_code)
        .map(|(_, name)| *name);
    let prefix = match library {
        Some("SSL") => crate::modules::codes::SSL_.as_str().to_owned(),
        Some(library) => format!("ERR_OSSL_{library}_"),
        None => crate::modules::codes::OSSL_.as_str().to_owned(),
    };
    format!("{prefix}{}", reason.to_ascii_uppercase().replace(' ', "_"))
}

pub(crate) fn decorated(
    context: &mut NativeContext<'_>,
    stack: openssl::error::ErrorStack,
) -> RootedError {
    match create(context, &stack, true) {
        Ok(error) => context.throw(error),
        Err(error) => error,
    }
}

pub(crate) fn list(
    context: &mut NativeContext<'_>,
    stack: openssl::error::ErrorStack,
) -> RootedError {
    match create(context, &stack, false) {
        Ok(error) => context.throw(error),
        Err(error) => error,
    }
}

/// CryptoJob failures retain their SDK operation message and the complete
/// actual native error queue with the same shared decoration authority.
#[cfg(quench_openssl_provider)]
pub(crate) fn job_failure(
    context: &mut NativeContext<'_>,
    stack: &openssl::error::ErrorStack,
    text: &str,
) -> RootedError {
    match create_message(context, stack, true, Some(text)) {
        Ok(error) => context.throw(error),
        Err(error) => error,
    }
}

unsafe extern "C" {
    fn ERR_error_string_n(code: std::ffi::c_ulong, output: *mut std::ffi::c_char, length: usize);
}
