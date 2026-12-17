//! Hash jobs and the digest inventory: the constructor and the names `getHashes` reports.
use super::errors::native_error;
use super::requests::HashRequest;
use super::*;
use crate::modules::event_target_shared_vm::{install_members, Attrs, DataValue, Key, Member};
use crate::modules::node_errors_shared_vm::{throw_plain_coded, ErrorClass};
use std::sync::Arc;

/// The argument index at which a hash job's cSHAKE options begin.
const HASH_OPTIONS_START: usize = 4;
/// The bits in one byte, which a hash job's output length is counted in.
const HASH_LENGTH_UNIT: u32 = u8::BITS;

pub(crate) fn create_hash(
    c: &mut Context<'_>,
    job: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let [mode_arg, name_arg, input_arg, length_arg]: [RootId; 4] = first_args(c, args);
    let mode = job_mode(c, mode_arg)?;
    let request = hash_request(c, mode, name_arg, input_arg, length_arg, args)?;
    // Async/WebCrypto native jobs own the constructor-time snapshot. Sync jobs
    // retain their original BufferSource and read it when run synchronously.
    let mut fields = vec![("mode", mode_arg)];
    if mode == SYNC {
        fields.push(("data", input_arg));
    }
    register(
        c,
        job,
        &fields,
        "HASHREQUEST",
        Some(RecordedRequest::Hash(request).into()),
    )
}
/// Validates a hash job's algorithm, input, output length and options into its request.
fn hash_request(
    c: &mut Context<'_>,
    mode: u32,
    name_arg: RootId,
    input_arg: RootId,
    length_arg: RootId,
    args: &[RootId],
) -> Result<HashRequest, RootedError> {
    let Some(name) = c.string_text(name_arg)? else {
        return Err(fail(c, "Hash algorithm must be a string"));
    };
    let digest = named_digest(c, &name)?;
    let Some(bytes) = c.bytes_prefix_rooted(input_arg, usize::MAX) else {
        return Err(fail(c, "Hash input must be a BufferSource"));
    };
    if bytes.len() > i32::MAX as usize {
        let error = c.range_error_rooted("data is too big")?;
        return Err(c.throw(error));
    }
    let length = hash_output_length(c, length_arg);
    check_output_length(c, length, &digest)?;
    check_hash_options(c, args)?;
    Ok(HashRequest {
        digest,
        input: (mode != SYNC).then_some(bytes),
        output_length: length,
    })
}
/// The digest a hash algorithm name resolves to. Native jobs use ncrypto's
/// `Digest::FromName`, not the public Hash cache: a known legacy descriptor
/// resolves its provider at actual execution, while a provider-only algorithm
/// retains the fetched Md it genuinely owns.
pub(super) fn named_digest(
    c: &mut Context<'_>,
    name: &str,
) -> Result<Arc<super::super::crypto_digest::Digest>, RootedError> {
    super::super::crypto_digest::Digest::from_sdk_name(name)
        .map(Arc::new)
        .map_err(|_| {
            digest_type_error(
                c,
                &format!(
                    "Invalid digest: {}",
                    super::super::crypto_strings::null_terminated_prefix(name)
                ),
            )
        })
}
/// The requested output length in bytes, when the job names a valid one.
fn hash_output_length(c: &mut Context<'_>, arg: RootId) -> Option<usize> {
    c.rooted_value(arg)
        .and_then(|value| value.as_number())
        .filter(|n| *n >= 0.0 && *n <= u32::MAX as f64 && n.fract() == 0.0)
        .map(|n| (n as u32 / HASH_LENGTH_UNIT) as usize)
}
/// A requested length must be the digest's own size, unless the digest is an XOF.
fn check_output_length(
    c: &mut Context<'_>,
    length: Option<usize>,
    digest: &super::super::crypto_digest::Digest,
) -> Result<(), RootedError> {
    if length.is_some_and(|length| length != digest.size() && !digest.is_xof()) {
        return Err(digest_type_error(c, "Digest method not supported"));
    }
    Ok(())
}
/// A hash job takes no cSHAKE options: every option argument must be `undefined`.
fn check_hash_options(c: &mut Context<'_>, args: &[RootId]) -> Result<(), RootedError> {
    let customized = args.get(HASH_OPTIONS_START..).is_some_and(|options| {
        options.iter().any(|value| {
            !c.rooted_value(*value)
                .is_some_and(|value| value.is_undefined())
        })
    });
    if customized {
        return Err(digest_type_error(
            c,
            "Customized cSHAKE digest parameters are not supported by this native job",
        ));
    }
    Ok(())
}
fn digest_type_error(c: &mut Context<'_>, message: &str) -> RootedError {
    throw_plain_coded(
        c,
        ErrorClass::TypeError,
        crate::modules::codes::CRYPTO_INVALID_DIGEST,
        message,
    )
}
pub(crate) fn digest_inventory(c: &mut Context<'_>, aliases: bool) -> Result<RootId, RootedError> {
    let shared = node_state(c);
    let synchronized = shared
        .borrow_mut()
        .modules
        .crypto_secret_jobs
        .digests
        .synchronize(super::super::crypto_provider_shared_vm::fips_generation);
    synchronized.map_err(|error| native_error(c, Failure::Digest(error)))?;
    if aliases {
        alias_inventory(c, &shared)
    } else {
        name_inventory(c, &shared)
    }
}

/// The aliases object: each digest name mapped to its id.
fn alias_inventory(
    c: &mut Context<'_>,
    shared: &std::rc::Rc<std::cell::RefCell<crate::host::SharedNodeState>>,
) -> Result<RootId, RootedError> {
    let values = shared
        .borrow()
        .modules
        .crypto_secret_jobs
        .digests
        .aliases()
        .map(|(name, id)| (name.to_owned(), id))
        .collect::<Vec<_>>();
    let result = c.null_object_rooted()?;
    for (name, id) in values {
        let value = c.number(id as f64);
        let key = c.string_rooted(&name);
        let member = Member::Data(Key::Rooted(key), DataValue::Capture(0));
        install_members(c, result, &[member], Attrs::ENUMERABLE, &[value])?;
    }
    Ok(result)
}

/// The array of digest names.
fn name_inventory(
    c: &mut Context<'_>,
    shared: &std::rc::Rc<std::cell::RefCell<crate::host::SharedNodeState>>,
) -> Result<RootId, RootedError> {
    let names = shared
        .borrow()
        .modules
        .crypto_secret_jobs
        .digests
        .names()
        .map(str::to_owned)
        .collect::<Vec<_>>();
    let values = names
        .into_iter()
        .map(|name| c.string_rooted(&name))
        .collect::<Vec<_>>();
    c.array_rooted(&values)
}
/// The digest a name resolves to, for jobs whose invalid-digest message quotes the name as given.
pub(super) fn named_digest_plain(
    c: &mut Context<'_>,
    name: &str,
) -> Result<Arc<super::super::crypto_digest::Digest>, RootedError> {
    super::super::crypto_digest::Digest::from_sdk_name(name)
        .map(Arc::new)
        .map_err(|_| digest_type_error(c, &format!("Invalid digest: {name}")))
}
