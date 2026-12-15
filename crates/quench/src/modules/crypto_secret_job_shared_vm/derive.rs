//! The asynchronous forms of `crypto.pbkdf2`, `crypto.scrypt` and `crypto.hkdf`: each derivation
//! runs on the native pool as Node's `PBKDF2Job`, `ScryptJob` and `HKDFJob` do, as an async resource
//! of the job's type, so its callback runs under the context the call was made in.
use crate::modules::event_target_shared_vm::{Attrs, DataValue, Key, Member, install_members};
use super::*;
use crate::host::shared_vm::operation;

/// A derivation the pool runs: its bytes, or the OpenSSL stack of its failure.
pub(crate) type Derivation =
    Box<dyn FnOnce() -> Result<Material, openssl::error::ErrorStack> + Send>;

/// How the derived bytes reach the callback: a `Buffer` (`pbkdf2`, `scrypt`) or an `ArrayBuffer`
/// (`hkdf`).
#[derive(Clone, Copy)]
pub(crate) enum Derived {
    Buffer,
    ArrayBuffer,
}

/// Runs `derive` on the native pool as a job of async resource type `resource_type`. Once its bytes
/// arrive, `callback(error)` or `callback(null, bytes)` runs with the job as receiver (Node's
/// `job.ondone`).
pub(crate) fn derive_async(
    c: &mut Context<'_>,
    resource_type: &str,
    derived: Derived,
    derive: Derivation,
    callback: RootId,
) -> Result<RootId, RootedError> {
    let job = c.object_rooted()?;
    let mode = c.number(f64::from(ASYNC));
    register(c, job, &[("mode", mode)], resource_type, None)?;
    let done = c.host_function_with_data(operation!("cryptoDerivedDone"), callback)?;
    install_members(
        c,
        job,
        &[
            Member::Data(Key::Name("ondone"), DataValue::Capture(0)),
        ],
        Attrs::ENUMERABLE,
        &[done],
    )?;
    let record = record(c, job)?;
    let started = c.boolean(true);
    install_members(
        c,
        record,
        &[
            Member::Data(Key::Name("started"), DataValue::Capture(0)),
        ],
        Attrs::ENUMERABLE,
        &[started],
    )?;
    let work: Work = Box::new(move || {
        let bytes = derive().map_err(Failure::Derive)?;
        Ok(match derived {
            Derived::Buffer => Output::Buffer(bytes),
            Derived::ArrayBuffer => Output::Derived(bytes),
        })
    });
    run::run_async(c, job, record, ASYNC, work)?;
    Ok(c.undefined())
}

/// A derivation job's `ondone(error, bytes)`: `callback(error)`, or `callback(null, bytes)`.
pub(crate) fn derived_done(
    c: &mut Context<'_>,
    job: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let callback = c.host_function_data()?;
    let missing = c.undefined();
    let [error, bytes]: [RootId; 2] = arguments(args, missing);
    if crate::modules::js::is_undefined(c, error) {
        let null = c.null();
        c.call_rooted(callback, job, &[null, bytes])?;
    } else {
        c.call_rooted(callback, job, &[error])?;
    }
    Ok(missing)
}
