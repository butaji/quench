//! Actual X509 data supplies TLS peer-certificate projections.
use crate::modules::event_target_shared_vm::{install_members, Attrs, DataValue, Key, Member};
use openssl::x509::{X509NameEntryRef, X509NameRef, X509Ref};
use quench_runtime::{NativeContext, RootId, RootedError};
/// The key of one name entry: its short name, or its OID text when unnamed.
fn entry_key(
    context: &mut NativeContext<'_>,
    entry: &X509NameEntryRef,
) -> Result<String, RootedError> {
    if entry.object().nid() == openssl::nid::Nid::UNDEF {
        return Ok(entry.object().to_string());
    }
    Ok(entry
        .object()
        .nid()
        .short_name()
        .map_err(|error| crate::modules::crypto_error_shared_vm::decorated(context, error))?
        .to_owned())
}

/// Each name key with its values, in first-appearance order.
fn name_fields(
    context: &mut NativeContext<'_>,
    name: &X509NameRef,
) -> Result<Vec<(String, Vec<String>)>, RootedError> {
    let mut fields: Vec<(String, Vec<String>)> = Vec::new();
    for entry in name.entries() {
        let key = entry_key(context, entry)?;
        // Node omits X509 name components that OpenSSL cannot convert to a
        // string (for example BIT STRING or SEQUENCE values). A malformed
        // component must not make otherwise readable certificate metadata
        // unusable.
        let Ok(value) = entry.data().to_string() else {
            continue;
        };
        if let Some((_, values)) = fields.iter_mut().find(|(name, _)| *name == key) {
            values.push(value);
        } else {
            fields.push((key, vec![value]));
        }
    }
    Ok(fields)
}

/// Defines `key` on `object`: a string when it has one value, an array otherwise.
fn define_name_field(
    context: &mut NativeContext<'_>,
    object: RootId,
    key: &str,
    values: &[String],
) -> Result<(), RootedError> {
    let values = values
        .iter()
        .map(|value| context.string_rooted(value))
        .collect::<Vec<_>>();
    let value = if values.len() == 1 {
        values[0]
    } else {
        context.array_rooted(&values)?
    };
    let key = context.string_rooted(key);
    install_members(
        context,
        object,
        &[Member::Data(Key::Rooted(key), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[value],
    )?;
    Ok(())
}

fn name_object(context: &mut NativeContext<'_>, name: &X509NameRef) -> Result<RootId, RootedError> {
    let fields = name_fields(context, name)?;
    let object = context.object_rooted()?;
    let null = context.null();
    context.set_prototype_rooted(object, null)?;
    for (key, values) in fields {
        define_name_field(context, object, &key, &values)?;
    }
    Ok(object)
}
fn escaped_name(bytes: &[u8]) -> String {
    const ASCII_PRINTABLE_START: u8 = b' ';
    const ASCII_PRINTABLE_END: u8 = b'~';
    let safe = bytes.iter().all(|byte| {
        (ASCII_PRINTABLE_START..=ASCII_PRINTABLE_END).contains(byte)
            && !matches!(byte, b'"' | b'\\' | b',' | b'\'')
    });
    if safe {
        return String::from_utf8_lossy(bytes).into_owned();
    }
    let mut out = String::from("\"");
    for byte in bytes {
        match byte {
            b'\\' => out.push_str("\\\\"),
            b'"' => out.push_str("\\\""),
            byte if (ASCII_PRINTABLE_START..=ASCII_PRINTABLE_END).contains(byte)
                && *byte != b',' =>
            {
                out.push(char::from(*byte))
            }
            byte => out.push_str(&format!("\\u00{byte:02x}")),
        }
    }
    out.push('"');
    out
}
fn escaped_utf8_name(value: &str) -> String {
    let safe = value.chars().all(|character| {
        (!character.is_control() || character == '\t') && !matches!(character, '"' | '\\' | ',')
    });
    if safe {
        return value.to_owned();
    }
    let mut out = String::from("\"");
    for character in value.chars() {
        match character {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            ',' => out.push_str("\\u002c"),
            character if character.is_control() => {
                let code = character as u32;
                if code <= LATIN1_ESCAPE_MAX {
                    out.push_str(&format!("\\u00{code:02x}"));
                } else {
                    out.push_str(&format!("\\u{code:04x}"));
                }
            }
            character => out.push(character),
        }
    }
    out.push('"');
    out
}

const IPV4_OCTETS: usize = std::mem::size_of::<std::net::Ipv4Addr>();
const IPV6_OCTETS: usize = std::mem::size_of::<std::net::Ipv6Addr>();

struct MemoryBio(*mut openssl_sys::BIO);

#[repr(C)]
struct OtherName {
    type_id: *mut openssl_sys::ASN1_OBJECT,
    value: *mut openssl_sys::ASN1_TYPE,
}

#[repr(C)]
struct Asn1Type {
    type_id: std::ffi::c_int,
    value: *mut std::ffi::c_void,
}

impl MemoryBio {
    fn new() -> Result<Self, openssl::error::ErrorStack> {
        let pointer = unsafe { openssl_sys::BIO_new(openssl_sys::BIO_s_mem()) };
        if pointer.is_null() {
            Err(openssl::error::ErrorStack::get())
        } else {
            Ok(Self(pointer))
        }
    }

    fn as_ptr(&self) -> *mut openssl_sys::BIO {
        self.0
    }

    fn text(&self) -> String {
        let mut pointer = std::ptr::null_mut();
        let length = unsafe { openssl_sys::BIO_get_mem_data(self.0, &mut pointer) };
        if length <= 0 || pointer.is_null() {
            String::new()
        } else {
            let bytes =
                unsafe { std::slice::from_raw_parts(pointer.cast::<u8>(), length as usize) };
            String::from_utf8_lossy(bytes).into_owned()
        }
    }
}

impl Drop for MemoryBio {
    fn drop(&mut self) {
        unsafe { openssl_sys::BIO_free_all(self.0) };
    }
}

fn distinguished_name(
    name: &openssl::x509::X509NameRef,
) -> Result<String, openssl::error::ErrorStack> {
    use foreign_types::ForeignTypeRef;
    let bio = MemoryBio::new()?;
    // OpenSSL's RFC2253 printer matches Node's field order and separators.
    // Node leaves Unicode and control characters unescaped here, then applies
    // JSON-safe escaping to the complete rendered name below.
    const XN_FLAG_RFC2253_UNESCAPED_UTF8_CTRL: u64 = 0x0111_0311;
    let result = unsafe {
        X509_NAME_print_ex(
            bio.as_ptr(),
            name.as_ptr(),
            0,
            XN_FLAG_RFC2253_UNESCAPED_UTF8_CTRL,
        )
    };
    if result < 0 {
        return Err(openssl::error::ErrorStack::get());
    }
    Ok(bio.text())
}

pub(crate) fn multiline_name(
    name: &openssl::x509::X509NameRef,
) -> Result<String, openssl::error::ErrorStack> {
    use foreign_types::ForeignTypeRef;
    let bio = MemoryBio::new()?;
    const XN_FLAG_MULTILINE: u64 = 0x0004_0013;
    let result = unsafe { X509_NAME_print_ex(bio.as_ptr(), name.as_ptr(), 0, XN_FLAG_MULTILINE) };
    if result < 0 {
        return Err(openssl::error::ErrorStack::get());
    }
    Ok(bio.text())
}

fn registered_id(object: *mut openssl_sys::ASN1_OBJECT) -> Option<String> {
    if object.is_null() {
        return None;
    }
    let required = unsafe { openssl_sys::OBJ_obj2txt(std::ptr::null_mut(), 0, object, 1) };
    if required <= 0 || required > MAX_REGISTERED_ID_LEN {
        return None;
    }
    let mut buffer = vec![0u8; required as usize + 1];
    let written = unsafe {
        openssl_sys::OBJ_obj2txt(buffer.as_mut_ptr().cast(), buffer.len() as i32, object, 1)
    };
    (written > 0).then(|| String::from_utf8_lossy(&buffer[..written as usize]).into_owned())
}

/// Longest dotted OID text `OBJ_obj2txt` may report, bounding the buffer allocated for it.
const MAX_REGISTERED_ID_LEN: std::ffi::c_int = 4096;
/// Largest code point written as a two-digit `\u00XX` escape (Latin-1).
const LATIN1_ESCAPE_MAX: u32 = 0xff;
/// ASN.1 universal tags of the string types that OtherName values carry.
const ASN1_UTF8STRING_TAG: std::ffi::c_int = 12;
const ASN1_IA5STRING_TAG: std::ffi::c_int = 22;

/// The label and ASN.1 type tag of an OtherName whose OID this module renders.
fn other_name_kind(oid: &str) -> Option<(&'static str, std::ffi::c_int)> {
    match oid {
        "1.3.6.1.5.5.7.8.5" => Some(("XmppAddr", ASN1_UTF8STRING_TAG)),
        "1.3.6.1.5.5.7.8.7" => Some(("SRVName", ASN1_IA5STRING_TAG)),
        _ => None,
    }
}

/// The UTF-8 text of an ASN.1 string value.
fn asn1_text(value: *mut std::ffi::c_void) -> Option<String> {
    let string = value.cast::<openssl_sys::ASN1_STRING>();
    let length = unsafe { openssl_sys::ASN1_STRING_length(string) };
    if length < 0 {
        return None;
    }
    let bytes = if length == 0 {
        &[][..]
    } else {
        let data = unsafe { openssl_sys::ASN1_STRING_get0_data(string) };
        if data.is_null() {
            return None;
        }
        unsafe { std::slice::from_raw_parts(data, length as usize) }
    };
    std::str::from_utf8(bytes).ok().map(str::to_owned)
}

fn other_name_value(name: *mut openssl_sys::GENERAL_NAME) -> Option<(String, String)> {
    if name.is_null() {
        return None;
    }
    let general = unsafe { &*name };
    if general.d.is_null() {
        return None;
    }
    let other = unsafe { &*general.d.cast::<OtherName>() };
    let oid = registered_id(other.type_id)?;
    let (label, expected_type) = other_name_kind(&oid)?;
    if other.value.is_null() {
        return None;
    }
    let value = unsafe { &*other.value.cast::<Asn1Type>() };
    if value.type_id != expected_type || value.value.is_null() {
        return None;
    }
    let text = asn1_text(value.value)?;
    if expected_type == ASN1_IA5STRING_TAG && !text.is_ascii() {
        return None;
    }
    Some((label.to_owned(), text))
}

fn other_name(name: *mut openssl_sys::GENERAL_NAME) -> Option<String> {
    let (label, value) = other_name_value(name)?;
    Some(format!(
        "othername:{}",
        escaped_utf8_name(&format!("{label}:{value}"))
    ))
}

unsafe extern "C" {
    fn X509_NAME_print_ex(
        output: *mut openssl_sys::BIO,
        name: *const openssl_sys::X509_NAME,
        indent: std::ffi::c_int,
        flags: std::ffi::c_ulong,
    ) -> std::ffi::c_int;
}
#[path = "certificate/access.rs"]
mod access;
#[path = "certificate/alt_names.rs"]
mod alt_names;
use access::info_access_property;
use alt_names::subject_alt_name_property;

pub(crate) fn legacy(
    context: &mut NativeContext<'_>,
    cert: &X509Ref,
) -> Result<RootId, RootedError> {
    use foreign_types::ForeignTypeRef;
    let object = context.object_rooted()?;
    name_properties(context, object, cert)?;
    subject_alt_name_property(context, object, cert)?;
    info_access_property(context, object, cert)?;
    let ca = unsafe {
        openssl_sys::X509_get_extension_flags(cert.as_ptr()) & openssl_sys::EXFLAG_CA != 0
    };
    let value = context.boolean(ca);
    install_members(
        context,
        object,
        &[Member::Data(Key::Name("ca"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[value],
    )?;
    public_key_properties(context, object, cert)?;
    validity_properties(context, object, cert)?;
    fingerprint_properties(context, object, cert)?;
    serial_and_der_properties(context, object, cert)?;
    Ok(object)
}

/// `subject` and `issuer`, each as a name object.
fn name_properties(
    context: &mut NativeContext<'_>,
    object: RootId,
    cert: &X509Ref,
) -> Result<(), RootedError> {
    let subject = name_object(context, cert.subject_name())?;
    let key = context.string_rooted("subject");
    install_members(
        context,
        object,
        &[Member::Data(Key::Rooted(key), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[subject],
    )?;
    let issuer = name_object(context, cert.issuer_name())?;
    install_members(
        context,
        object,
        &[Member::Data(Key::Name("issuer"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[issuer],
    )
}

/// `modulus`, `bits`, `exponent` and `pubkey` of an RSA public key.
fn public_key_properties(
    context: &mut NativeContext<'_>,
    object: RootId,
    cert: &X509Ref,
) -> Result<(), RootedError> {
    let key = cert
        .public_key()
        .map_err(|error| crate::modules::crypto_error_shared_vm::decorated(context, error))?;
    if let Ok(rsa) = key.rsa() {
        rsa_properties(context, object, &key, &rsa)?;
    }
    Ok(())
}

fn rsa_properties(
    context: &mut NativeContext<'_>,
    object: RootId,
    key: &openssl::pkey::PKeyRef<openssl::pkey::Public>,
    rsa: &openssl::rsa::Rsa<openssl::pkey::Public>,
) -> Result<(), RootedError> {
    let modulus = rsa
        .n()
        .to_hex_str()
        .map_err(|error| crate::modules::crypto_error_shared_vm::decorated(context, error))?;
    let value = context.string_rooted(&modulus);
    install_members(
        context,
        object,
        &[Member::Data(Key::Name("modulus"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[value],
    )?;
    let value = context.number(f64::from(rsa.n().num_bits()));
    install_members(
        context,
        object,
        &[Member::Data(Key::Name("bits"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[value],
    )?;
    let exponent = rsa
        .e()
        .to_hex_str()
        .map_err(|error| crate::modules::crypto_error_shared_vm::decorated(context, error))?;
    let value = context.string_rooted(&format!("0x{}", exponent.trim_start_matches('0')));
    install_members(
        context,
        object,
        &[Member::Data(Key::Name("exponent"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[value],
    )?;
    let bytes = key
        .public_key_to_der()
        .map_err(|error| crate::modules::crypto_error_shared_vm::decorated(context, error))?;
    let value = crate::modules::buffer_shared_vm::from_bytes(context, &bytes)?;
    install_members(
        context,
        object,
        &[Member::Data(Key::Name("pubkey"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[value],
    )
}

/// `valid_from` and `valid_to`.
fn validity_properties(
    context: &mut NativeContext<'_>,
    object: RootId,
    cert: &X509Ref,
) -> Result<(), RootedError> {
    for (name, text) in [
        ("valid_from", cert.not_before().to_string()),
        ("valid_to", cert.not_after().to_string()),
    ] {
        let value = context.string_rooted(&text);
        let install_key = context.string_rooted(name);
        install_members(
            context,
            object,
            &[Member::Data(
                Key::Rooted(install_key),
                DataValue::Capture(0),
            )],
            Attrs::ENUMERABLE,
            &[value],
        )?;
    }
    Ok(())
}

/// The `fingerprint` family: colon-separated upper-case hex digests of the certificate.
fn fingerprint_properties(
    context: &mut NativeContext<'_>,
    object: RootId,
    cert: &X509Ref,
) -> Result<(), RootedError> {
    for (name, digest) in [
        ("fingerprint", openssl::hash::MessageDigest::sha1()),
        ("fingerprint256", openssl::hash::MessageDigest::sha256()),
        ("fingerprint512", openssl::hash::MessageDigest::sha512()),
    ] {
        let bytes = cert
            .digest(digest)
            .map_err(|error| crate::modules::crypto_error_shared_vm::decorated(context, error))?;
        let text = bytes
            .iter()
            .map(|byte| format!("{byte:02X}"))
            .collect::<Vec<_>>()
            .join(":");
        let value = context.string_rooted(&text);
        let install_key = context.string_rooted(name);
        install_members(
            context,
            object,
            &[Member::Data(
                Key::Rooted(install_key),
                DataValue::Capture(0),
            )],
            Attrs::ENUMERABLE,
            &[value],
        )?;
    }
    Ok(())
}

/// `serialNumber` in hex, and the DER encoding as `raw`.
fn serial_and_der_properties(
    context: &mut NativeContext<'_>,
    object: RootId,
    cert: &X509Ref,
) -> Result<(), RootedError> {
    let serial = cert
        .serial_number()
        .to_bn()
        .and_then(|value| value.to_hex_str())
        .map_err(|error| crate::modules::crypto_error_shared_vm::decorated(context, error))?;
    let value = context.string_rooted(&serial);
    install_members(
        context,
        object,
        &[Member::Data(
            Key::Name("serialNumber"),
            DataValue::Capture(0),
        )],
        Attrs::ENUMERABLE,
        &[value],
    )?;
    let bytes = cert
        .to_der()
        .map_err(|error| crate::modules::crypto_error_shared_vm::decorated(context, error))?;
    let value = crate::modules::buffer_shared_vm::from_bytes(context, &bytes)?;
    install_members(
        context,
        object,
        &[Member::Data(Key::Name("raw"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[value],
    )
}

use crate::modules::js;
