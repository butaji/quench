//! Draft native SecretKeyGenJob. Uses the configured SDK's key policy and classes.
use super::crypto_secret_material::Material;
use crate::modules::event_target_shared_vm::{install_members, Attrs, DataValue, Key, Member};
use crate::modules::host_members::{define_data, define_value};
use crate::modules::js::weak_position;
use crate::modules::js::{first_args, get, memo, node_state, Context};
use crate::modules::native_task_pool::Completion;
use quench_runtime::{HostWeakRoot, RootId, RootedError};

#[cfg(quench_openssl_provider)]
#[path = "crypto_secret_job_shared_vm/aes.rs"]
mod aes;
#[cfg(quench_openssl_provider)]
#[path = "crypto_secret_job_shared_vm/asymmetric.rs"]
mod asymmetric;
#[path = "crypto_secret_job_shared_vm/create.rs"]
mod create;
#[cfg(quench_openssl_provider)]
mod derive;
#[cfg(quench_openssl_provider)]
#[path = "crypto_secret_job_shared_vm/digests.rs"]
mod digests;
#[path = "crypto_secret_job_shared_vm/encode.rs"]
mod encode;
#[path = "crypto_secret_job_shared_vm/errors.rs"]
mod errors;
#[path = "crypto_secret_job_shared_vm/install.rs"]
mod install;
#[cfg(quench_openssl_provider)]
#[path = "crypto_secret_job_shared_vm/kdf.rs"]
mod kdf;
#[cfg(quench_openssl_provider)]
#[path = "crypto_kem_request.rs"]
pub(crate) mod kem_request;
#[cfg(quench_openssl_provider)]
#[path = "crypto_kmac_request.rs"]
pub(crate) mod kmac_request;
#[path = "crypto_secret_job_shared_vm/lifecycle.rs"]
mod lifecycle;
#[cfg(quench_openssl_provider)]
#[path = "crypto_secret_job_shared_vm/mac.rs"]
mod mac;
#[path = "crypto_secret_job_shared_vm/queue.rs"]
mod queue;
#[cfg(quench_openssl_provider)]
#[path = "crypto_secret_job_shared_vm/requests.rs"]
mod requests;
#[path = "crypto_secret_job_shared_vm/run.rs"]
mod run;
#[cfg(quench_openssl_provider)]
#[path = "crypto_secret_job_shared_vm/sign.rs"]
mod sign;
#[cfg(quench_openssl_provider)]
#[path = "crypto_secret_job_shared_vm/work.rs"]
mod work;

pub(crate) use create::create;
#[cfg(quench_openssl_provider)]
pub(crate) use derive::{derive_async, derived_done, Derivation, Derived};
#[cfg(quench_openssl_provider)]
pub(crate) use encode::encode_bytes;
pub(crate) use install::install;
pub(crate) use run::{complete, poll, run};

#[cfg(quench_openssl_provider)]
pub(crate) use aes::{create_aes, create_chacha};
#[cfg(quench_openssl_provider)]
pub(crate) use asymmetric::{
    create_dh_bits, create_kem_decapsulate, create_kem_encapsulate, create_rsa_cipher,
};
#[cfg(quench_openssl_provider)]
pub(crate) use create::{
    create_dh_pair, create_dsa_pair, create_ec_pair, create_named_pair, create_random,
    create_rsa_pair,
};
#[cfg(quench_openssl_provider)]
pub(crate) use digests::{create_hash, digest_inventory};
#[cfg(quench_openssl_provider)]
pub(crate) use kdf::{create_argon2, create_hkdf, create_pbkdf2};
#[cfg(quench_openssl_provider)]
pub(crate) use mac::{create_hmac, create_kmac};
#[cfg(quench_openssl_provider)]
pub(crate) use sign::create_sign;

use crate::modules::node_errors_shared_vm::ensure;
#[cfg(quench_openssl_provider)]
use crate::modules::node_errors_shared_vm::throw_out_of_range;
#[cfg(quench_openssl_provider)]
use requests::{NativeRequest, PlainRequest, RecordedRequest};

const ASYNC: u32 = 0;
const SYNC: u32 = 1;
const WEBCRYPTO: u32 = 2;
pub(crate) const BITS_PER_BYTE: u32 = u8::BITS;
const CACHE: &str = "\0crypto:secret-job";
/// Node's `kKeyTypePublic` and `kKeyTypePrivate`: the first argument of a key job.
const NODE_KEY_TYPE_PUBLIC: f64 = crate::modules::crypto_key_layout::Kind::Public as u32 as f64;
const NODE_KEY_TYPE_PRIVATE: f64 = crate::modules::crypto_key_layout::Kind::Private as u32 as f64;

#[derive(Default)]
pub(crate) struct State {
    running: Vec<Running>,
    resources: Vec<Resource>,
    #[cfg(quench_openssl_provider)]
    configured: Vec<Configured>,
    #[cfg(quench_openssl_provider)]
    pub(crate) digests: super::crypto_digest_cache::Registry,
}
struct Resource {
    identity: HostWeakRoot,
    id: u64,
}
#[cfg(quench_openssl_provider)]
struct Configured {
    identity: HostWeakRoot,
    request: NativeRequest,
}
enum Output {
    #[cfg(quench_openssl_provider)]
    Random(Material),
    #[cfg(quench_openssl_provider)]
    Signature(super::crypto_signature_request::Output),
    Key(Material),
    #[cfg(quench_openssl_provider)]
    Digest(Vec<u8>),
    #[cfg(quench_openssl_provider)]
    Cipher(Vec<u8>),
    #[cfg(quench_openssl_provider)]
    Derived(Material),
    /// A derivation's bytes its callback receives as a `Buffer` (`derive_async`).
    #[cfg(quench_openssl_provider)]
    Buffer(Material),
    #[cfg(quench_openssl_provider)]
    KeyPair(super::crypto_keypair_request::Pair),
    #[cfg(quench_openssl_provider)]
    Kem(kem_request::Result),
}
enum Failure {
    #[cfg(quench_openssl_provider)]
    Pbkdf2(openssl::error::ErrorStack),
    #[cfg(quench_openssl_provider)]
    Argon2(openssl::error::ErrorStack),
    #[cfg(quench_openssl_provider)]
    Sign(super::crypto_asymmetric::KeyError),
    #[cfg(quench_openssl_provider)]
    RsaCipher(super::crypto_asymmetric::KeyError),
    #[cfg(quench_openssl_provider)]
    DhBits(openssl::error::ErrorStack),
    #[cfg(quench_openssl_provider)]
    Hmac(super::crypto_digest::DigestError),
    Crypto(openssl::error::ErrorStack),
    WorkerDisconnected,
    #[cfg(quench_openssl_provider)]
    Digest(super::crypto_digest::DigestError),
    #[cfg(quench_openssl_provider)]
    Cipher(openssl::error::ErrorStack),
    #[cfg(quench_openssl_provider)]
    Hkdf(openssl::error::ErrorStack),
    /// `crypto.pbkdf2`, `scrypt` or `hkdf`'s failure (`derive_async`).
    #[cfg(quench_openssl_provider)]
    Derive(openssl::error::ErrorStack),
    #[cfg(quench_openssl_provider)]
    Kmac(openssl::error::ErrorStack),
    #[cfg(quench_openssl_provider)]
    KeyPair(super::crypto_asymmetric::KeyError),
    #[cfg(quench_openssl_provider)]
    Kem {
        decapsulation: bool,
    },
}
type Outcome = Result<Output, Failure>;
/// The native computation a job's worker thread runs once, yielding its outcome.
type Work = Box<dyn FnOnce() -> Outcome + Send>;
enum Delivery {
    Pending(Completion<Outcome>),
    Ready(Outcome),
}
struct Running {
    identity: HostWeakRoot,
    result: Delivery,
}

fn generate(bits: u32, mode: u32) -> Outcome {
    let bytes = if mode == WEBCRYPTO {
        u64::from(bits).div_ceil(u64::from(BITS_PER_BYTE))
    } else {
        u64::from(bits) / u64::from(BITS_PER_BYTE)
    };
    let mut material = Material::new(vec![0; bytes as usize]);
    openssl::rand::rand_priv_bytes(&mut material).map_err(Failure::Crypto)?;
    if mode == WEBCRYPTO && !bits.is_multiple_of(BITS_PER_BYTE) {
        if let Some(last) = material.last_mut() {
            *last &= u8::MAX << (BITS_PER_BYTE - bits % BITS_PER_BYTE);
        }
    }
    Ok(Output::Key(material))
}

fn fail(c: &mut Context<'_>, text: &str) -> RootedError {
    match c.type_error_rooted(text) {
        Ok(e) => c.throw(e),
        Err(e) => e,
    }
}
/// A cipher job's direction: encryption when its cipher mode is zero. Its family names the
/// messages of the job's failures.
#[cfg(quench_openssl_provider)]
fn cipher_direction(
    c: &mut Context<'_>,
    mode_arg: RootId,
    cipher_arg: RootId,
    family: &str,
) -> Result<bool, RootedError> {
    if uint(c, mode_arg)? != WEBCRYPTO {
        return Err(fail(c, &format!("Invalid {family} crypto job mode")));
    }
    let cipher_mode = uint(c, cipher_arg)?;
    if cipher_mode > 1 {
        return Err(fail(c, &format!("Invalid {family} cipher mode")));
    }
    Ok(cipher_mode == 0)
}
/// A job's mode argument: an integer no larger than `WEBCRYPTO`, the last of the modes.
fn job_mode(c: &mut Context<'_>, arg: RootId) -> Result<u32, RootedError> {
    let mode = uint(c, arg)?;
    if mode > WEBCRYPTO {
        return Err(fail(c, "Invalid crypto job mode"));
    }
    Ok(mode)
}
fn uint(c: &mut Context<'_>, arg: RootId) -> Result<u32, RootedError> {
    let n = c.rooted_value(arg).and_then(|v| v.as_number());
    match n {
        Some(n) if n >= 0.0 && n <= u32::MAX as f64 && n.fract() == 0.0 => Ok(n as u32),
        _ => Err(fail(c, "Expected uint32 crypto job argument")),
    }
}
/// The jobs' shared API, built by the first job or binding that needs it (`crypto.pbkdf2` runs a
/// job before any code asks for the binding).
fn api(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    memo(c, CACHE, install::install_api)
}
pub(crate) fn executor(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let [resolve, reject]: [RootId; 2] = first_args(c, args);
    let record = c.host_function_data()?;
    install_members(
        c,
        record,
        &[
            Member::Data(Key::Name("resolve"), DataValue::Capture(0)),
            Member::Data(Key::Name("reject"), DataValue::Capture(1)),
        ],
        Attrs::ENUMERABLE,
        &[resolve, reject],
    )?;
    Ok(c.undefined())
}
fn record(c: &mut Context<'_>, job: RootId) -> Result<RootId, RootedError> {
    let api = api(c)?;
    let map = get(c, api, "jobs")?;
    let record = c.weak_map_get_rooted(map, job)?;
    ensure(c.is_object_rooted(record)?, || {
        fail(c, "Invalid SecretKeyGenJob receiver")
    })?;
    Ok(record)
}
fn register(
    c: &mut Context<'_>,
    job: RootId,
    fields: &[(&str, RootId)],
    resource_type: &str,
    #[cfg(quench_openssl_provider)] request: Option<NativeRequest>,
) -> Result<RootId, RootedError> {
    let api = api(c)?;
    let record = build_record(c, fields)?;
    let map = get(c, api, "jobs")?;
    let setter = get(c, api, "set")?;
    c.call_rooted(setter, map, &[job, record])?;
    let shared = node_state(c);
    let id = super::async_hooks_shared_vm::create_context(&shared);
    let id_value = c.number(id as f64);
    define_data(
        c,
        record,
        &[(Key::Name("asyncId"), id_value)],
        Attrs::ENUMERABLE,
    )?;
    let identity = c.host_weak_root(job)?;
    shared
        .borrow_mut()
        .modules
        .crypto_secret_jobs
        .resources
        .push(Resource { identity, id });
    #[cfg(quench_openssl_provider)]
    if let Some(request) = request {
        configure_job(c, &shared, job, request)?;
    }
    super::async_hooks_shared_vm::emit_init(c, job, resource_type, id)?;
    Ok(job)
}

/// Checks a job's mode, builds its request and registers it: `build` returns the fields its
/// record keeps beside the mode, and the native request.
#[cfg(quench_openssl_provider)]
fn create_job(
    c: &mut Context<'_>,
    job: RootId,
    mode_arg: RootId,
    resource_type: &str,
    build: impl FnOnce(
        &mut Context<'_>,
        u32,
    ) -> Result<(Vec<(&'static str, RootId)>, NativeRequest), RootedError>,
) -> Result<RootId, RootedError> {
    let mode = job_mode(c, mode_arg)?;
    let (mut fields, request) = build(c, mode)?;
    fields.insert(0, ("mode", mode_arg));
    register(c, job, &fields, resource_type, Some(request))
}

/// Records the native request of a job that is configured for the OpenSSL provider.
#[cfg(quench_openssl_provider)]
fn configure_job(
    c: &mut Context<'_>,
    shared: &std::rc::Rc<std::cell::RefCell<crate::host::SharedNodeState>>,
    job: RootId,
    request: NativeRequest,
) -> Result<(), RootedError> {
    let identity = c.host_weak_root(job)?;
    shared
        .borrow_mut()
        .modules
        .crypto_secret_jobs
        .configured
        .push(Configured { identity, request });
    Ok(())
}
/// Builds the JavaScript record of a crypto secret job from its fields, not yet started.
fn build_record(c: &mut Context<'_>, fields: &[(&str, RootId)]) -> Result<RootId, RootedError> {
    let record = c.null_object_rooted()?;
    for (name, value) in fields {
        {
            define_value(c, record, name, *value, Attrs::ENUMERABLE)?;
        }
    }
    let no = c.boolean(false);
    define_data(c, record, &[(Key::Name("started"), no)], Attrs::ENUMERABLE)?;
    Ok(record)
}
#[cfg(quench_openssl_provider)]
fn take_request(c: &mut Context<'_>, job: RootId) -> Result<Option<NativeRequest>, RootedError> {
    let shared = node_state(c);
    let identities = shared
        .borrow()
        .modules
        .crypto_secret_jobs
        .configured
        .iter()
        .map(|job| job.identity)
        .collect::<Vec<_>>();
    if let Some(i) = weak_position(c, identities, job)? {
        let configured = shared
            .borrow_mut()
            .modules
            .crypto_secret_jobs
            .configured
            .remove(i);
        c.release_host_weak_root(configured.identity);
        return Ok(Some(configured.request));
    }
    Ok(None)
}
