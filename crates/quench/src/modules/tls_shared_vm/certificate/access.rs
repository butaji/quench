//! Authority information access (`infoAccess`, `infoaccess`) projected from a certificate.

use super::*;
use crate::modules::event_target_shared_vm::{install_members, Attrs, DataValue, Key, Member};

/// `infoAccess` (grouped values per `method - kind` key) and `infoaccess` (display lines).
pub(super) fn info_access_property(
    context: &mut NativeContext<'_>,
    object: RootId,
    cert: &X509Ref,
) -> Result<(), RootedError> {
    let Some(access) = cert.authority_info() else {
        return Ok(());
    };
    let info_access = context.object_rooted()?;
    let null = context.null();
    context.set_prototype_rooted(info_access, null)?;
    let (fields, display) = access_fields(access);
    define_access_fields(context, info_access, fields)?;
    install_members(
        context,
        object,
        &[Member::Data(Key::Name("infoAccess"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[info_access],
    )?;
    let text = context.string_rooted(&display.join("\n"));
    install_members(
        context,
        object,
        &[Member::Data(Key::Name("infoaccess"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[text],
    )
}

/// The grouped `method - kind` values and the display lines of an authority-info list.
fn access_fields(
    access: openssl::stack::Stack<openssl::x509::AccessDescription>,
) -> (Vec<(String, Vec<String>)>, Vec<String>) {
    use foreign_types::ForeignTypeRef;
    let mut fields: Vec<(String, Vec<String>)> = Vec::new();
    let mut display = Vec::new();
    for description in access {
        let method = description.method().to_string();
        let location = description.location();
        let native = unsafe { &*location.as_ptr() };
        if native.type_ == openssl_sys::GEN_OTHERNAME {
            let (name, value) = other_name_value(location.as_ptr())
                .unwrap_or_else(|| (String::new(), "<unsupported>".to_owned()));
            let key = format!("{method} - othername");
            let display_value = if name.is_empty() {
                escaped_name(value.as_bytes())
            } else {
                escaped_utf8_name(&format!("{name}:{value}"))
            };
            display.push(format!("{key}:{display_value}"));
            let property_value = if name.is_empty() {
                value
            } else {
                format!("{name}:{value}")
            };
            push_access_value(&mut fields, key, property_value);
            continue;
        }
        let (kind, raw) = access_location(location, native);
        let key = format!("{method} - {kind}");
        display.push(format!("{key}:{}", escaped_name(raw.as_bytes())));
        push_access_value(&mut fields, key, raw);
    }
    (fields, display)
}

/// The kind label and value of one authority-info location other than `othername`.
fn access_location(
    location: &openssl::x509::GeneralNameRef,
    native: &openssl_sys::GENERAL_NAME,
) -> (&'static str, String) {
    match native.type_ {
        openssl_sys::GEN_DNS => (
            "DNS",
            location.dnsname().unwrap_or("<unsupported>").to_owned(),
        ),
        openssl_sys::GEN_EMAIL => (
            "email",
            location.email().unwrap_or("<unsupported>").to_owned(),
        ),
        openssl_sys::GEN_URI => ("URI", location.uri().unwrap_or("<unsupported>").to_owned()),
        openssl_sys::GEN_IPADD => ("IP Address", access_ip_text(location)),
        openssl_sys::GEN_DIRNAME => {
            let value = location
                .directory_name()
                .and_then(|name| distinguished_name(name).ok())
                .unwrap_or_else(|| "<unsupported>".to_owned());
            ("DirName", value)
        }
        openssl_sys::GEN_RID => (
            "Registered ID",
            registered_id(native.d.cast()).unwrap_or_else(|| "<unsupported>".to_owned()),
        ),
        _ => ("othername", "<unsupported>".to_owned()),
    }
}

/// An authority-info IP address: dotted for IPv4, compressed for IPv6, else unsupported.
fn access_ip_text(location: &openssl::x509::GeneralNameRef) -> String {
    let bytes = location.ipaddress().unwrap_or_default();
    match bytes.len() {
        IPV4_OCTETS => {
            std::net::Ipv4Addr::from(<[u8; IPV4_OCTETS]>::try_from(bytes).unwrap()).to_string()
        }
        IPV6_OCTETS => {
            std::net::Ipv6Addr::from(<[u8; IPV6_OCTETS]>::try_from(bytes).unwrap()).to_string()
        }
        _ => "<unsupported>".to_owned(),
    }
}

/// Appends `value` under `key`, grouping the values that share a key.
fn push_access_value(fields: &mut Vec<(String, Vec<String>)>, key: String, value: String) {
    if let Some((_, values)) = fields.iter_mut().find(|(field, _)| *field == key) {
        values.push(value);
    } else {
        fields.push((key, vec![value]));
    }
}

/// Defines each grouped authority-info key as an array of its values.
fn define_access_fields(
    context: &mut NativeContext<'_>,
    info_access: RootId,
    fields: Vec<(String, Vec<String>)>,
) -> Result<(), RootedError> {
    for (key, values) in fields {
        let values = values
            .iter()
            .map(|value| context.string_rooted(value))
            .collect::<Vec<_>>();
        let value = context.array_rooted(&values)?;
        let key = context.string_rooted(&key);
        install_members(
            context,
            info_access,
            &[Member::Data(Key::Rooted(key), DataValue::Capture(0))],
            Attrs::ENUMERABLE,
            &[value],
        )?;
    }
    Ok(())
}
