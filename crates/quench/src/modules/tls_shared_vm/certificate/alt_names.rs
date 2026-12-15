//! Subject alternative names (`subjectaltname`) projected from a certificate's general names.

use super::*;
use crate::modules::event_target_shared_vm::{install_members, Attrs, DataValue, Key, Member};

/// `subjectaltname`: each general name rendered, or the `DNS:` sentinel when one cannot be.
pub(super) fn subject_alt_name_property(
    context: &mut NativeContext<'_>,
    object: RootId,
    cert: &X509Ref,
) -> Result<(), RootedError> {
    use foreign_types::ForeignTypeRef;
    if let Some(names) = cert.subject_alt_names() {
        let mut values = Vec::new();
        for name in names {
            let Some(value) = general_name_text(context, &name)? else {
                // Preserve the present-SAN sentinel for GeneralName
                // choices that OpenSSL can decode but cannot render.
                values.clear();
                values.push("DNS:".to_owned());
                break;
            };
            values.push(value);
        }
        let value = context.string_rooted(&values.join(", "));
        install_members(
            context,
            object,
            &[Member::Data(
                Key::Name("subjectaltname"),
                DataValue::Capture(0),
            )],
            Attrs::ENUMERABLE,
            &[value],
        )?;
    } else if unsafe {
        openssl_sys::X509_get_ext_by_NID(cert.as_ptr(), openssl_sys::NID_subject_alt_name, -1) >= 0
    } {
        // Keep a malformed but present SAN from falling back to the subject
        // common name. Node's legacy projection uses this nonmatching sentinel
        // when OpenSSL cannot decode the extension's GeneralName choices.
        let value = context.string_rooted("DNS:");
        install_members(
            context,
            object,
            &[Member::Data(
                Key::Name("subjectaltname"),
                DataValue::Capture(0),
            )],
            Attrs::ENUMERABLE,
            &[value],
        )?;
    }
    Ok(())
}

/// The text of one `subjectaltname` entry, or `None` for a choice that cannot be rendered.
fn general_name_text(
    context: &mut NativeContext<'_>,
    name: &openssl::x509::GeneralNameRef,
) -> Result<Option<String>, RootedError> {
    use foreign_types::ForeignTypeRef;
    let native = unsafe { &*name.as_ptr() };
    match native.type_ {
        openssl_sys::GEN_DNS | openssl_sys::GEN_EMAIL | openssl_sys::GEN_URI => {
            Ok(Some(prefixed_general_name(native)))
        }
        openssl_sys::GEN_IPADD => Ok(Some(ip_general_name(name))),
        openssl_sys::GEN_DIRNAME => directory_general_name(context, name).map(Some),
        openssl_sys::GEN_RID => Ok(Some(registered_general_name(native))),
        openssl_sys::GEN_OTHERNAME => Ok(Some(
            other_name(name.as_ptr()).unwrap_or_else(|| "othername:<unsupported>".to_owned()),
        )),
        openssl_sys::GEN_X400 => Ok(Some("X400Name:<unsupported>".to_owned())),
        openssl_sys::GEN_EDIPARTY => Ok(Some("EdiPartyName:<unsupported>".to_owned())),
        _ => Ok(None),
    }
}

/// `DNS:`, `email:` or `URI:` followed by the escaped name bytes.
fn prefixed_general_name(native: &openssl_sys::GENERAL_NAME) -> String {
    let prefix = match native.type_ {
        openssl_sys::GEN_DNS => "DNS:",
        openssl_sys::GEN_EMAIL => "email:",
        _ => "URI:",
    };
    let pointer = native.d.cast::<openssl_sys::ASN1_STRING>();
    let length = unsafe { openssl_sys::ASN1_STRING_length(pointer) } as usize;
    let bytes = if length == 0 {
        &[][..]
    } else {
        unsafe { std::slice::from_raw_parts(openssl_sys::ASN1_STRING_get0_data(pointer), length) }
    };
    format!("{prefix}{}", escaped_name(bytes))
}

/// `IP Address:` followed by the dotted or colon-hex form of the address.
fn ip_general_name(name: &openssl::x509::GeneralNameRef) -> String {
    let bytes = name.ipaddress().unwrap();
    if bytes.len() == IPV4_OCTETS {
        let address = std::net::Ipv4Addr::from(<[u8; IPV4_OCTETS]>::try_from(bytes).unwrap());
        format!("IP Address:{address}")
    } else if bytes.len() == IPV6_OCTETS {
        let groups = bytes
            .as_chunks::<{ std::mem::size_of::<u16>() }>()
            .0
            .iter()
            .map(|pair| format!("{:X}", u16::from_be_bytes(*pair)))
            .collect::<Vec<_>>();
        format!("IP Address:{}", groups.join(":"))
    } else {
        format!("IP Address:<invalid length={}>", bytes.len())
    }
}

/// `DirName:` followed by the escaped distinguished name.
fn directory_general_name(
    context: &mut NativeContext<'_>,
    name: &openssl::x509::GeneralNameRef,
) -> Result<String, RootedError> {
    let Some(name) = name.directory_name() else {
        return Ok("DirName:<unsupported>".to_owned());
    };
    let text = distinguished_name(name)
        .map_err(|error| crate::modules::crypto_error_shared_vm::decorated(context, error))?;
    Ok(format!("DirName:{}", escaped_utf8_name(&text)))
}

/// `Registered ID:` followed by the object's dotted form.
fn registered_general_name(native: &openssl_sys::GENERAL_NAME) -> String {
    match registered_id(native.d.cast()) {
        Some(object) => format!("Registered ID:{object}"),
        None => "Registered ID:<unsupported>".to_owned(),
    }
}
