//! The constructors of secret-key generation, random-bytes and key-pair generation jobs.
use super::*;

pub(crate) fn create(
    c: &mut Context<'_>,
    job: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let missing = c.undefined();
    let [
        mode_arg,
        bits_arg,
        algorithm_arg,
        usages_arg,
        extractable_arg,
    ]: [RootId; 5] = arguments(args, missing);
    let mode = uint(c, mode_arg)?;
    if mode > WEBCRYPTO {
        return Err(fail(c, "Invalid crypto job mode"));
    }
    uint(c, bits_arg)?;
    let fields = [
        ("mode", mode_arg),
        ("bits", bits_arg),
        ("algorithm", algorithm_arg),
        ("usages", usages_arg),
        ("extractable", extractable_arg),
    ];
    register(
        c,
        job,
        &fields,
        "KEYGENREQUEST",
        #[cfg(quench_openssl_provider)]
        None,
    )
}
#[cfg(quench_openssl_provider)]
pub(crate) fn create_random(
    c: &mut Context<'_>,
    job: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let missing = c.undefined();
    let [mode_arg, destination_arg, offset_arg, size_arg]: [RootId; 4] = arguments(args, missing);
    let mode = uint(c, mode_arg)?;
    if mode != ASYNC && mode != SYNC {
        return Err(fail(c, "Invalid random bytes job mode"));
    }
    let offset = uint(c, offset_arg)? as usize;
    let size = uint(c, size_arg)? as usize;
    // Capture intrinsic backing/byte range before init hooks can change public
    // properties. This rooted view never crosses the worker boundary.
    let (destination, setter) = super::super::crypto_provider_shared_vm::random_destination(
        c,
        destination_arg,
        offset,
        size,
    )?;
    register(
        c,
        job,
        &[
            ("mode", mode_arg),
            ("randomDestination", destination),
            ("randomSetter", setter),
        ],
        "RANDOMBYTESREQUEST",
        Some(PlainRequest::Random(size).into()),
    )
}
#[cfg(quench_openssl_provider)]
pub(crate) fn create_rsa_pair(
    c: &mut Context<'_>,
    job: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    create_pair(
        c,
        job,
        args,
        super::super::crypto_keypair_request::Family::Rsa,
    )
}
#[cfg(quench_openssl_provider)]
pub(crate) fn create_ec_pair(
    c: &mut Context<'_>,
    job: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    create_pair(
        c,
        job,
        args,
        super::super::crypto_keypair_request::Family::Ec,
    )
}
#[cfg(quench_openssl_provider)]
pub(crate) fn create_dsa_pair(
    c: &mut Context<'_>,
    job: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    create_pair(
        c,
        job,
        args,
        super::super::crypto_keypair_request::Family::Dsa,
    )
}
#[cfg(quench_openssl_provider)]
pub(crate) fn create_dh_pair(
    c: &mut Context<'_>,
    job: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    create_pair(
        c,
        job,
        args,
        super::super::crypto_keypair_request::Family::Dh,
    )
}
#[cfg(quench_openssl_provider)]
pub(crate) fn create_named_pair(
    c: &mut Context<'_>,
    job: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    create_pair(
        c,
        job,
        args,
        super::super::crypto_keypair_request::Family::Named,
    )
}
#[cfg(quench_openssl_provider)]
fn create_pair(
    c: &mut Context<'_>,
    job: RootId,
    args: &[RootId],
    family: super::super::crypto_keypair_request::Family,
) -> Result<RootId, RootedError> {
    let (request, fields) = super::super::crypto_keypair_config::configure(c, family, args)?;
    register(
        c,
        job,
        &fields,
        "KEYPAIRGENREQUEST",
        Some(PlainRequest::KeyPair(request).into()),
    )
}
