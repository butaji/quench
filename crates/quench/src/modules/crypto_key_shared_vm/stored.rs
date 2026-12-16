//! A stored key's own methods: its type, and the material of its secret, asymmetric or bytes record.
use super::dispatch::Call;
use super::*;
use crate::modules::node_errors_shared_vm::ensure;

/// A stored key's own method: its type, or the material held by its secret or bytes record.
pub(super) fn stored_key_method(
    c: &mut Context<'_>,
    call: &Call<'_>,
    op: &str,
) -> Result<RootId, RootedError> {
    let value = lookup(c, call.state, "handles", call.receiver)?;
    ensure(!c.is_object_rooted(value)?, || {
        fail(c, "Invalid key handle")
    })?;
    if op == "getKeyType" {
        return get(c, value, "type");
    }
    #[cfg(quench_openssl_provider)]
    if let Some(result) = asymmetric_key_method(c, call, op)? {
        return Ok(result);
    }
    if let Some(result) = secret_key_method(c, call, op)? {
        return Ok(result);
    }
    let bytes = get(c, value, "bytes")?;
    let Some(bytes) = c.view_bytes_rooted(bytes) else {
        return Err(fail(c, "Uninitialized key handle"));
    };
    bytes_key_method(c, call, value, op, &bytes)
}

#[cfg(quench_openssl_provider)]
fn asymmetric_key_method(
    c: &mut Context<'_>,
    call: &Call<'_>,
    op: &str,
) -> Result<Option<RootId>, RootedError> {
    let Some(key) = super::super::crypto_asymmetric_shared_vm::key(c, call.receiver)? else {
        return Ok(None);
    };
    let result = match op {
        "export" => super::super::crypto_asymmetric_shared_vm::export(c, call.receiver, call.args)?,
        "equals" => {
            let other = super::super::crypto_asymmetric_shared_vm::key(c, call.arg)?;
            c.boolean(other.is_some_and(|other| key.kind() == other.kind() && key.equals(&other)))
        }
        _ => return Err(fail(c, "Asymmetric key has no symmetric size")),
    };
    Ok(Some(result))
}

fn secret_key_method(
    c: &mut Context<'_>,
    call: &Call<'_>,
    op: &str,
) -> Result<Option<RootId>, RootedError> {
    let Some(bytes) = super::super::crypto_key_material_shared_vm::secret(c, call.receiver)? else {
        return Ok(None);
    };
    let result = match op {
        "getSymmetricKeySize" => c.number(bytes.len() as f64),
        "export" => super::super::buffer_shared_vm::from_bytes(c, &bytes)?,
        "equals" => {
            let other = super::super::crypto_key_material_shared_vm::secret(c, call.arg)?;
            c.boolean(other.is_some_and(|other| {
                bytes.len() == other.len() && openssl::memcmp::eq(&bytes, &other)
            }))
        }
        _ => return Err(fail(c, "Invalid secret key operation")),
    };
    Ok(Some(result))
}

fn bytes_key_method(
    c: &mut Context<'_>,
    call: &Call<'_>,
    value: RootId,
    op: &str,
    bytes: &[u8],
) -> Result<RootId, RootedError> {
    match op {
        "getSymmetricKeySize" => Ok(c.number(bytes.len() as f64)),
        "export" => {
            let bytes = c.uint8_array_rooted(bytes)?;
            let constructor = super::super::buffer_shared_vm::fast_buffer_constructor(c)?;
            c.construct_rooted(constructor, constructor, &[bytes])
        }
        _ => bytes_equals(c, call, value, bytes),
    }
}

fn bytes_equals(
    c: &mut Context<'_>,
    call: &Call<'_>,
    value: RootId,
    bytes: &[u8],
) -> Result<RootId, RootedError> {
    let other = lookup(c, call.state, "handles", call.arg)?;
    ensure(!c.is_object_rooted(other)?, || {
        fail(c, "Invalid key handle")
    })?;
    let kind = get(c, value, "type")?;
    let kind = c.to_number(kind)?;
    let other_kind = get(c, other, "type")?;
    let other_kind = c.to_number(other_kind)?;
    if kind != other_kind {
        return Ok(c.boolean(false));
    }
    let other = get(c, other, "bytes")?;
    let Some(other) = c.view_bytes_rooted(other) else {
        return Err(fail(c, "Uninitialized key handle"));
    };
    let equal = if kind == KEY_TYPE_SECRET {
        bytes.len() == other.len() && openssl::memcmp::eq(bytes, &other)
    } else {
        match (public_material(bytes), public_material(&other)) {
            (Ok(left), Ok(right)) => left.public_eq(&right),
            (Err(error), _) | (_, Err(error)) => {
                let error = super::super::crypto_error_shared_vm::create(c, &error, false)?;
                return Err(c.throw(error));
            }
        }
    };
    Ok(c.boolean(equal))
}

fn public_material(
    bytes: &[u8],
) -> Result<openssl::pkey::PKey<openssl::pkey::Public>, openssl::error::ErrorStack> {
    use openssl::pkey::PKey;
    PKey::public_key_from_der(bytes)
        .or_else(|_| PKey::public_key_from_pem(bytes))
        .or_else(|_| {
            let private =
                PKey::private_key_from_der(bytes).or_else(|_| PKey::private_key_from_pem(bytes))?;
            PKey::public_key_from_der(&private.public_key_to_der()?)
        })
}
