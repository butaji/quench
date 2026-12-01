//! The names a class element's key stands for: a method's and a field's storage name, and the
//! numeric-like keys a field layout leaves out.
use super::*;

pub(super) fn class_method_name(key: &PropertyKey<'_>) -> Option<String> {
    match key {
        PropertyKey::StaticIdentifier(id) => Some(id.name.to_string()),
        PropertyKey::PrivateIdentifier(id) => Some(id.name.to_string()),
        PropertyKey::StringLiteral(value) if super::super::string::is_well_formed(value) => {
            Some(value.value.to_string())
        }
        PropertyKey::NumericLiteral(value) => Some(crate::number_to_string::format(value.value)),
        PropertyKey::BigIntLiteral(value) => Some(value.value.to_string()),
        _ => None,
    }
}

pub(super) fn class_field_storage_name(
    compiler: &mut Compiler<'_>,
    key: &PropertyKey<'_>,
) -> Option<String> {
    match key {
        PropertyKey::PrivateIdentifier(identifier) => {
            Some(compiler.private_name_text(identifier.span))
        }
        _ => class_method_name(key),
    }
}

/// Whether a field key could name an array index or another canonical numeric string, which
/// a receiver's layout of constant fields leaves out: every one starts with a digit or `-`,
/// or is `Infinity` or `NaN`.
pub(super) fn numeric_like_key(key: &str) -> bool {
    key.starts_with(|first: char| first.is_ascii_digit() || first == '-')
        || key == "Infinity"
        || key == "NaN"
}

pub(super) fn computed_field_key_name(start: u32) -> String {
    format!("\0quench:computed-field-key:{start}")
}
