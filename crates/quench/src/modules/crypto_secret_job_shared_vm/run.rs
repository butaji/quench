//! The worker life of a crypto job: `run` starts it, `poll` and `complete` deliver its outcome.
use crate::modules::host_members::define_data;
use crate::modules::event_target_shared_vm::{Attrs, DataValue, Key, Member, install_members};
use super::encode::encode_output;
use super::errors::{exception, native_error};
use super::*;
use crate::host::shared_vm::operation;
use std::sync::mpsc::{self, TryRecvError};

pub(crate) fn run(c: &mut Context<'_>, job: RootId, _: &[RootId]) -> Result<RootId, RootedError> {
    let record = record(c, job)?;
    let started = get(c, record, "started")?;
    if c.truthy_rooted(started)? {
        return Err(fail(c, "Crypto job already started"));
    }
    let mode = get(c, record, "mode")?;
    let mode = uint(c, mode)?;
    let work = take_work(c, job, record, mode)?;
    let yes = c.boolean(true);
    define_data(c, record, &[(Key::Name("started"), yes)], Attrs::ENUMERABLE)?;
    if mode == SYNC {
        return run_sync(c, record, mode, work);
    }
    run_async(c, job, record, mode, work)
}
#[cfg(quench_openssl_provider)]
fn take_work(
    c: &mut Context<'_>,
    job: RootId,
    record: RootId,
    mode: u32,
) -> Result<Work, RootedError> {
    match take_request(c, job)? {
        Some(request) => super::work::native_work(c, record, request),
        None => generate_work(c, record, mode),
    }
}
#[cfg(not(quench_openssl_provider))]
fn take_work(
    c: &mut Context<'_>,
    _: RootId,
    record: RootId,
    mode: u32,
) -> Result<Work, RootedError> {
    generate_work(c, record, mode)
}
fn generate_work(c: &mut Context<'_>, record: RootId, mode: u32) -> Result<Work, RootedError> {
    let bits = get(c, record, "bits")?;
    let bits = uint(c, bits)?;
    let work: Work = Box::new(move || generate(bits, mode));
    Ok(work)
}
fn run_sync(
    c: &mut Context<'_>,
    record: RootId,
    mode: u32,
    work: Work,
) -> Result<RootId, RootedError> {
    let result = work().map_err(|failure| native_error(c, failure));
    let result = result.and_then(|output| encode_output(c, record, output, mode));
    let missing = c.undefined();
    match result {
        Ok(key) => c.array_rooted(&[missing, key]),
        Err(error) => {
            let error = exception(c, error)?;
            c.array_rooted(&[error, missing])
        }
    }
}
pub(super) fn run_async(
    c: &mut Context<'_>,
    job: RootId,
    record: RootId,
    mode: u32,
    work: Work,
) -> Result<RootId, RootedError> {
    let promise = if mode == WEBCRYPTO {
        webcrypto_promise(c, record)?
    } else {
        c.undefined()
    };
    // A queued native callback owns job -> WeakMap record -> algorithm/resolvers.
    // The worker receives only native values; it never touches VM roots.
    let data = c.array_rooted(&[job, record])?;
    submit_running(c, job, work)?;
    if let Err(error) = queue::queue(c, data, false) {
        let shared = node_state(c);
        let entry = shared
            .borrow_mut()
            .modules
            .crypto_secret_jobs
            .running
            .pop()
            .expect("just inserted");
        c.release_host_weak_root(entry.identity);
        return Err(error);
    }
    Ok(promise)
}
/// Hands the work to the native pool and records the job as running until its result arrives.
fn submit_running(c: &mut Context<'_>, job: RootId, work: Work) -> Result<(), RootedError> {
    let identity = c.host_weak_root(job)?;
    let (sender, receiver) = mpsc::channel();
    let shared = node_state(c);
    let worker = shared.borrow_mut().native.tasks.submit(move || {
        let result = work();
        let _ = sender.send(result);
    });
    if let Err(error) = worker {
        c.release_host_weak_root(identity);
        return Err(RootedError::host(error.to_string()));
    }
    shared
        .borrow_mut()
        .modules
        .crypto_secret_jobs
        .running
        .push(Running {
            identity,
            result: Delivery::Pending(receiver),
        });
    Ok(())
}
fn webcrypto_promise(c: &mut Context<'_>, record: RootId) -> Result<RootId, RootedError> {
    let api = api(c)?;
    let ctor = get(c, api, "Promise")?;
    let executor = c.host_function_with_data(operation!("cryptoSecretJobExecutor"), record)?;
    c.construct_rooted(ctor, ctor, &[executor])
}
/// The position of the job in the running list, by its identity.
fn running_index(c: &mut Context<'_>, job: RootId) -> Result<Option<usize>, RootedError> {
    let shared = node_state(c);
    let identities = shared
        .borrow()
        .modules
        .crypto_secret_jobs
        .running
        .iter()
        .map(|entry| entry.identity)
        .collect::<Vec<_>>();
    weak_position(c, identities, job)
}
pub(crate) fn poll(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> {
    let data = c.host_function_data()?;
    let job = get(c, data, "0")?;
    let index =
        running_index(c, job)?.ok_or_else(|| RootedError::host("Missing running crypto job"))?;
    let shared = node_state(c);
    let result = {
        let state = shared.borrow();
        match &state.modules.crypto_secret_jobs.running[index].result {
            Delivery::Pending(receiver) => receiver.try_recv(),
            Delivery::Ready(_) => {
                return Err(RootedError::host("Crypto completion already queued"));
            }
        }
    };
    let outcome = match result {
        Ok(outcome) => outcome,
        Err(TryRecvError::Empty) => {
            queue::queue(c, data, false)?;
            return Ok(c.undefined());
        }
        Err(TryRecvError::Disconnected) => {
            // Preserve disconnected worker failure as a host error, not empty material.
            shared.borrow_mut().modules.crypto_secret_jobs.running[index].result =
                Delivery::Ready(Err(Failure::WorkerDisconnected));
            queue::queue(c, data, true)?;
            return Ok(c.undefined());
        }
    };
    shared.borrow_mut().modules.crypto_secret_jobs.running[index].result = Delivery::Ready(outcome);
    queue::queue(c, data, true)?;
    Ok(c.undefined())
}
pub(crate) fn complete(
    c: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let data = c.host_function_data()?;
    let job = get(c, data, "0")?;
    let record = get(c, data, "1")?;
    let index =
        running_index(c, job)?.ok_or_else(|| RootedError::host("Missing completed crypto job"))?;
    let shared = node_state(c);
    let entry = shared
        .borrow_mut()
        .modules
        .crypto_secret_jobs
        .running
        .remove(index);
    c.release_host_weak_root(entry.identity);
    let Delivery::Ready(outcome) = entry.result else {
        return Err(RootedError::host("Crypto completion before worker result"));
    };
    let mode = get(c, record, "mode")?;
    let mode = uint(c, mode)?;
    let result = match outcome {
        Ok(output) => encode_output(c, record, output, mode),
        Err(failure) => Err(native_error(c, failure)),
    };
    let undefined = c.undefined();
    if mode == ASYNC {
        settle_async(c, job, result, undefined)?;
    } else {
        settle_webcrypto(c, record, result, undefined)?;
        install_webcrypto_callbacks(c, record, undefined)?;
    }
    Ok(undefined)
}

/// Defines the `resolve` and `reject` members a WebCrypto job's record carries once settled.
fn install_webcrypto_callbacks(c: &mut Context<'_>, record: RootId, undefined: RootId) -> Result<(), RootedError> {
    install_members(
        c,
        record,
        &[
            Member::Data(Key::Name("resolve"), DataValue::Capture(0)),
            Member::Data(Key::Name("reject"), DataValue::Capture(1)),
        ],
        Attrs::ENUMERABLE,
        &[undefined, undefined],
    )
}

fn settle_async(
    c: &mut Context<'_>,
    job: RootId,
    result: Result<RootId, RootedError>,
    undefined: RootId,
) -> Result<(), RootedError> {
    let callback = get(c, job, "ondone")?;
    let (error, key) = match result {
        Ok(key) => (undefined, key),
        Err(e) => (exception(c, e)?, undefined),
    };
    c.call_rooted(callback, job, &[error, key])?;
    Ok(())
}
fn settle_webcrypto(
    c: &mut Context<'_>,
    record: RootId,
    result: Result<RootId, RootedError>,
    undefined: RootId,
) -> Result<(), RootedError> {
    match result {
        Ok(key) => resolve_webcrypto(c, record, key, undefined),
        Err(error) => reject_webcrypto(c, record, error, undefined),
    }
}
fn resolve_webcrypto(
    c: &mut Context<'_>,
    record: RootId,
    key: RootId,
    undefined: RootId,
) -> Result<(), RootedError> {
    let resolve = get(c, record, "resolve")?;
    if !c.is_object_rooted(key)? {
        c.call_rooted(resolve, undefined, &[key])?;
        return Ok(());
    }
    // Suppress inherited then hooks during intrinsic promise
    // resolution for object results (CryptoKeys and byte arrays).
    let then = c.string_rooted("then");
    define_data(c, key, &[(Key::Rooted(then), undefined)], Attrs::HIDDEN)?;
    let settled = c.call_rooted(resolve, undefined, &[key]);
    let api = api(c)?;
    let delete = get(c, api, "delete")?;
    let cleanup = c.call_rooted(delete, undefined, &[key, then]);
    settled?;
    cleanup?;
    Ok(())
}
fn reject_webcrypto(
    c: &mut Context<'_>,
    record: RootId,
    error: RootedError,
    undefined: RootId,
) -> Result<(), RootedError> {
    let cause = exception(c, error)?;
    let api = api(c)?;
    let ctor = get(c, api, "DOMException")?;
    let options = c.null_object_rooted()?;
    let name = c.string_rooted("OperationError");
    install_members(
        c,
        options,
        &[
            Member::Data(Key::Name("name"), DataValue::Capture(0)),
            Member::Data(Key::Name("cause"), DataValue::Capture(1)),
        ],
        Attrs::ENUMERABLE,
        &[name, cause],
    )?;
    let message = c.string_rooted("The operation failed for an operation-specific reason");
    let error = c.construct_rooted(ctor, ctor, &[message, options])?;
    let reject = get(c, record, "reject")?;
    c.call_rooted(reject, undefined, &[error])?;
    Ok(())
}
