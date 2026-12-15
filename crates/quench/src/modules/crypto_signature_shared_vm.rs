//! Native incremental Sign/Verify handles for unchanged SDK sig.js.
//! Each weak identity owns one EVP digest context. Finalization consumes it;
//! no message chunks, private DER, or guest roots are retained here.
use super::{
    crypto_asymmetric::KeyKind,
    crypto_asymmetric_operations::SignatureOptions,
    crypto_asymmetric_shared_vm::native_key_type,
    crypto_signature_state::{Error, State as Signature},
};
use crate::host::NodeHost;
use crate::host::shared_vm::marked_operation;
use crate::modules::event_target_shared_vm::{Attr, Attrs, Key};
use crate::modules::host_members::define_data;
use crate::modules::js::weak_position;
use crate::modules::js::{
    Context, FIFTH_ARGUMENT, FOURTH_ARGUMENT, SEVENTH_ARGUMENT, SIXTH_ARGUMENT, THIRD_ARGUMENT,
    functions, node_state, remove_dead,
};
use crate::modules::node_errors_shared_vm::{ErrorClass, throw_plain_coded};
use quench_runtime::{HostWeakRoot, RootId, RootedError, Runtime};
#[derive(Default)]
pub(crate) struct State {
    handles: Vec<Handle>,
}
struct Handle {
    identity: HostWeakRoot,
    value: Signature,
}

fn error(c: &mut Context<'_>, error: Error) -> RootedError {
    match error {
        Error::UnknownDigest => throw_plain_coded(
            c,
            ErrorClass::TypeError,
            crate::modules::codes::CRYPTO_INVALID_DIGEST,
            "Invalid digest",
        ),
        Error::NotInitialized => throw_plain_coded(
            c,
            ErrorClass::Error,
            crate::modules::codes::CRYPTO_INVALID_STATE,
            "Not initialised",
        ),
        Error::UnsupportedOneShot => throw_plain_coded(
            c,
            ErrorClass::Error,
            crate::modules::codes::CRYPTO_UNSUPPORTED_OPERATION,
            "Unsupported crypto operation",
        ),
        Error::Digest(super::crypto_digest::DigestError::OpenSsl(stack))
        | Error::Key(super::crypto_asymmetric::KeyError::OpenSsl(stack)) => {
            super::crypto_error_shared_vm::decorated(c, stack)
        }
        Error::Key(super::crypto_asymmetric::KeyError::Unsupported("Malformed signature")) => {
            throw_plain_coded(
                c,
                ErrorClass::Error,
                crate::modules::codes::CRYPTO_OPERATION_FAILED,
                "Malformed signature",
            )
        }
        Error::Digest(..) | Error::Key(..) => throw_plain_coded(
            c,
            ErrorClass::Error,
            crate::modules::codes::CRYPTO_OPERATION_FAILED,
            "Signature operation failed",
        ),
    }
}
fn index(c: &mut Context<'_>, receiver: RootId) -> Result<usize, RootedError> {
    let shared = node_state(c);
    let identities = shared
        .borrow()
        .modules
        .crypto_signatures
        .handles
        .iter()
        .map(|handle| handle.identity)
        .collect::<Vec<_>>();
    if let Some(index) = weak_position(c, identities, receiver)? {
        return Ok(index);
    }
    Err(throw_plain_coded(
        c,
        ErrorClass::TypeError,
        crate::modules::codes::INVALID_THIS,
        "Invalid native signature receiver",
    ))
}
pub(crate) fn new(
    c: &mut Context<'_>,
    receiver: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let shared = node_state(c);
    let dead = remove_dead(
        &mut shared.borrow_mut().modules.crypto_signatures.handles,
        |handle| c.host_weak_root_is_live(handle.identity),
    );
    for handle in dead {
        c.release_host_weak_root(handle.identity);
    }
    let identity = c.host_weak_root(receiver)?;
    shared
        .borrow_mut()
        .modules
        .crypto_signatures
        .handles
        .push(Handle {
            identity,
            value: Signature::default(),
        });
    Ok(receiver)
}
pub(crate) fn init(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let index = index(c, receiver)?;
    let name = c.to_string(args[0])?;
    let shared = node_state(c);
    let result = shared.borrow_mut().modules.crypto_signatures.handles[index]
        .value
        .initialize(&name);
    result.map_err(|failure| error(c, failure))?;
    Ok(c.undefined())
}
pub(crate) fn update(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let index = index(c, receiver)?;
    let bytes = super::crypto_hash_shared_vm::input(c, args[0], args.get(1).copied())?;
    let shared = node_state(c);
    let result = shared.borrow_mut().modules.crypto_signatures.handles[index]
        .value
        .update(&bytes);
    result.map_err(|failure| error(c, failure))?;
    Ok(c.undefined())
}
const SALT_LENGTH_OPTION: usize = 1;
const ENCODING_OPTION: usize = 2;

fn options(
    c: &mut Context<'_>,
    args: &[RootId],
    offset: usize,
) -> Result<SignatureOptions, RootedError> {
    let mut number = |index| -> Result<Option<i32>, RootedError> {
        let Some(root) = args.get(index).copied() else {
            return Ok(None);
        };
        if c.rooted_value(root)
            .is_some_and(|value| value.is_undefined())
        {
            return Ok(None);
        }
        Ok(Some(c.to_number(root)? as i32))
    };
    let padding = number(offset)?.map(openssl::rsa::Padding::from_raw);
    let salt_length = number(offset + SALT_LENGTH_OPTION)?;
    let ieee_p1363 = number(offset + ENCODING_OPTION)?
        == Some(super::crypto_signature_request::Encoding::P1363 as i32);
    Ok(SignatureOptions {
        padding,
        salt_length,
        ieee_p1363,
    })
}
pub(crate) fn sign(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let index = index(c, receiver)?;
    let target = c.number(f64::from(native_key_type(KeyKind::Private)));
    let input = [
        target,
        args[0],
        args[1],
        args[THIRD_ARGUMENT],
        args[FOURTH_ARGUMENT],
        args[FIFTH_ARGUMENT],
    ];
    let key = super::crypto_asymmetric_shared_vm::import_input(c, KeyKind::Private, &input)?;
    let options = options(c, args, SIXTH_ARGUMENT)?;
    let shared = node_state(c);
    let result = shared.borrow_mut().modules.crypto_signatures.handles[index]
        .value
        .sign(&key, &options);
    let bytes = result.map_err(|failure| error(c, failure))?;
    super::buffer_shared_vm::from_bytes(c, &bytes)
}
pub(crate) fn verify(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let index = index(c, receiver)?;
    let target = c.number(f64::from(native_key_type(KeyKind::Public)));
    let input = [
        target,
        args[0],
        args[1],
        args[THIRD_ARGUMENT],
        args[FOURTH_ARGUMENT],
        args[FIFTH_ARGUMENT],
    ];
    let key = super::crypto_asymmetric_shared_vm::import_input(c, KeyKind::Public, &input)?;
    let signature = c
        .bytes_prefix_rooted(args[SIXTH_ARGUMENT], usize::MAX)
        .ok_or_else(|| RootedError::host("Native signature is not a BufferSource"))?;
    let options = options(c, args, SEVENTH_ARGUMENT)?;
    let shared = node_state(c);
    let result = shared.borrow_mut().modules.crypto_signatures.handles[index]
        .value
        .verify(&key, &signature, &options);
    let result = result.map_err(|failure| error(c, failure))?;
    Ok(c.boolean(result))
}
pub(crate) fn install(c: &mut Context<'_>, binding: RootId) -> Result<(), RootedError> {
    for (name, final_name, final_operation) in [
        ("Sign", "sign", marked_operation!("cryptoNativeSignFinal")),
        (
            "Verify",
            "verify",
            marked_operation!("cryptoNativeVerifyFinal"),
        ),
    ] {
        let constructor = c.host_constructor_named(
            crate::host::shared_vm::operation!("cryptoNativeSignatureNew"),
            name,
        )?;
        let prototype = c.object_rooted()?;
        functions(
            c,
            prototype,
            &[
                ("init", marked_operation!("cryptoNativeSignatureInit")),
                ("update", marked_operation!("cryptoNativeSignatureUpdate")),
                (final_name, final_operation),
            ],
        )?;
        link_prototype(c, constructor, prototype)?;
        define_data(
            c,
            binding,
            &[(Key::Name(name), constructor)],
            Attrs::ENUMERABLE,
        )?;
    }
    Ok(())
}

/// Ties a signature class to its prototype: the prototype's `constructor` and the class's
/// `prototype`, which is writable.
fn link_prototype(c: &mut Context<'_>, constructor: RootId, prototype: RootId) -> Result<(), RootedError> {
    define_data(
        c,
        prototype,
        &[(Key::Name("constructor"), constructor)],
        Attrs::HIDDEN,
    )?;
    define_data(
        c,
        constructor,
        &[(Key::Name("prototype"), prototype)],
        Attrs::of(&[Attr::Writable]),
    )
}
impl crate::host::Teardown for State {
    fn teardown(runtime: &mut Runtime<NodeHost>) {
        let shared = runtime.host_mut().shared_state();
        let handles = std::mem::take(&mut shared.borrow_mut().modules.crypto_signatures.handles);
        for handle in handles {
            runtime.release_host_weak_root(handle.identity);
        }
    }

    fn prune(runtime: &mut Runtime<NodeHost>) {
        let shared = runtime.host_mut().shared_state();
        let dead = remove_dead(
            &mut shared.borrow_mut().modules.crypto_signatures.handles,
            |handle| runtime.host_weak_root_is_live(handle.identity),
        );
        for handle in dead {
            runtime.release_host_weak_root(handle.identity);
        }
    }
}

crate::host::startup_snapshot::snap_empty!(State { handles } "a signature");
