//! The SubtleCrypto method entry points: each checks its receiver and argument count, runs
//! its operation body, and settles the promise it returns.

use super::*;
use crate::modules::node_errors_shared_vm::ensure;

/// Runs one SubtleCrypto method: the receiver and argument count checks, then `body`,
/// settling the promise it returns.
fn subtle_call(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
    index: usize,
    body: fn(&mut Context<'_>, Call, &[RootId]) -> Outcome,
) -> Outcome {
    let (method, _, required) = SUBTLE_METHODS[index];
    let call = Call { method };
    let result = (|| {
        let subtle = subtle_instance(c)?;
        ensure(!c.strict_equal_rooted(this, subtle)?, || {
            errors::throw(c, CryptoError::InvalidThis("SubtleCrypto"))
        })?;
        if args.len() < required {
            let noun = if required == 1 {
                "argument"
            } else {
                "arguments"
            };
            let message = format!(
                "{}: {required} {noun} required, but only {} present.",
                call.prefix(),
                args.len()
            );
            return Err(errors::throw(c, CryptoError::MissingArgsMessage(message)));
        }
        body(c, call, args)
    })();
    settled(c, result)
}

macro_rules! subtle_methods {
    ($($function:ident => $index:literal, $body:ident;)*) => {
        $(
            pub(crate) fn $function(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
                subtle_call(c, this, args, $index, $body)
            }
        )*
    };
}

subtle_methods! {
    subtle_encrypt => 0, encrypt_body;
    subtle_decrypt => 1, decrypt_body;
    subtle_sign => 2, sign_body;
    subtle_verify => 3, verify_body;
    subtle_digest => 4, digest_body;
    subtle_generate_key => 5, generate_key_body;
    subtle_derive_key => 6, derive_key_body;
    subtle_derive_bits => 7, derive_bits_body;
    subtle_import_key => 8, import_key_body;
    subtle_export_key => 9, export_key_body;
    subtle_wrap_key => 10, wrap_key_body;
    subtle_unwrap_key => 11, unwrap_key_body;
}

fn digest_body(c: &mut Context<'_>, call: Call, args: &[RootId]) -> Outcome {
    let algorithm = arg(c, args, 0);
    let data = call.buffer_source(c, args, Arg::Second)?;
    let hash = normalize_hash(c, algorithm)?;
    let digest =
        hash::digest_by_name(c, hash.openssl()).and_then(|digest| digest.hash(&data, None));
    let bytes = digest.map_err(|_| operation_failed(c))?;
    array_buffer(c, bytes)
}
