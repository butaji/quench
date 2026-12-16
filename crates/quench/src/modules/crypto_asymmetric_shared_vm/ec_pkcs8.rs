//! WebCrypto's EC private key export: PKCS#8 with the public point inside the RFC 5915 key.
use super::der::{
    der_error, encode_tlv, read_tlv, TAG_BIT_STRING, TAG_EC_PUBLIC_KEY, TAG_OCTET_STRING,
    TAG_SEQUENCE,
};
use super::*;
use crate::modules::node_errors_shared_vm::ensure;

/// Export an EC private key in WebCrypto's PKCS#8 form. Node embeds the public
/// point in the RFC 5915 ECPrivateKey inside PrivateKeyInfo, retaining the
/// outer PKCS#8 version 0. OpenSSL's generic serializer omits that inner
/// `[1] BIT STRING`; add it only for this WebCrypto-specific operation so
/// ordinary KeyObject PKCS#8 exports retain their existing encoding.
pub(crate) fn export_ec_private_pkcs8(
    c: &mut Context<'_>,
    handle: RootId,
) -> Result<RootId, RootedError> {
    let key = live_key(c, handle)?;
    if key.key_type_name().as_deref() != Some("ec") {
        let format = c.number(0.0);
        let encoding = c.number(1.0);
        return export(c, handle, &[format, encoding]);
    }
    let private_info = key
        .export(Format::Der, Encoding::Pkcs8, None, None)
        .map_err(|error| native_error(c, error))?;
    let public_point = key
        .raw_public(false)
        .map_err(|error| native_error(c, error))?;
    let bytes = Material::new(with_public_point(&private_info, &public_point)?);
    super::super::buffer_shared_vm::from_bytes(c, &bytes)
}

/// `private_info` (a PrivateKeyInfo) with `public_point` added to its ECPrivateKey.
fn with_public_point(private_info: &[u8], public_point: &[u8]) -> Result<Vec<u8>, RootedError> {
    let mut outer_cursor = 0usize;
    let (outer_tag, outer_content, _) =
        read_tlv(private_info, &mut outer_cursor).ok_or_else(der_error)?;
    if outer_tag != TAG_SEQUENCE || outer_cursor != private_info.len() {
        return Err(der_error());
    }
    let mut outer_items = Vec::new();
    let mut content_cursor = 0usize;
    let mut inserted_public = false;
    while content_cursor < outer_content.len() {
        let (tag, content, encoded) =
            read_tlv(outer_content, &mut content_cursor).ok_or_else(der_error)?;
        if tag != TAG_OCTET_STRING || inserted_public {
            outer_items.extend_from_slice(encoded);
            continue;
        }
        let key = with_key_public_point(content, public_point)?;
        outer_items.extend_from_slice(&encode_tlv(TAG_OCTET_STRING, &key));
        inserted_public = true;
    }
    ensure(!inserted_public, || der_error())?;
    Ok(encode_tlv(TAG_SEQUENCE, &outer_items))
}

/// The ECPrivateKey `key` (the contents of the PrivateKey octets), with `public_point` in
/// its `[1]` member when it has none.
fn with_key_public_point(key: &[u8], public_point: &[u8]) -> Result<Vec<u8>, RootedError> {
    let mut inner_cursor = 0usize;
    let (inner_tag, inner_content, _) = read_tlv(key, &mut inner_cursor).ok_or_else(der_error)?;
    if inner_tag != TAG_SEQUENCE || inner_cursor != key.len() {
        return Err(der_error());
    }
    let mut inner_items = Vec::new();
    let mut inner_content_cursor = 0usize;
    let mut has_public = false;
    while inner_content_cursor < inner_content.len() {
        let (item_tag, _, encoded) =
            read_tlv(inner_content, &mut inner_content_cursor).ok_or_else(der_error)?;
        has_public |= item_tag == TAG_EC_PUBLIC_KEY;
        inner_items.extend_from_slice(encoded);
    }
    if !has_public {
        // RFC 5915 [1] is EXPLICIT, and wraps a BIT STRING whose first
        // content octet records zero unused bits.
        let mut bit_string = Vec::with_capacity(public_point.len() + 1);
        bit_string.push(0);
        bit_string.extend_from_slice(public_point);
        let encoded_bit_string = encode_tlv(TAG_BIT_STRING, &bit_string);
        inner_items.extend_from_slice(&encode_tlv(TAG_EC_PUBLIC_KEY, &encoded_bit_string));
    }
    Ok(encode_tlv(TAG_SEQUENCE, &inner_items))
}
