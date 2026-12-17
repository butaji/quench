//! Node's `crypto` module and the WebCrypto globals, over OpenSSL.
//!
//! Every stateful object (a hash, cipher, signer, key, Diffie-Hellman party or certificate)
//! is a guest object carrying one host-private slot: the index of its native state in the
//! host's handle table. The table owns the OpenSSL contexts; a weak root per entry lets the
//! idle sweep release the state of objects the collector reclaimed.

pub(crate) mod binding;
pub(crate) mod cipher;
pub(crate) mod clone;
pub(crate) mod dh;
pub(crate) mod errors;
pub(crate) mod exports;
pub(crate) mod hash;
pub(crate) mod kdf;
pub(crate) mod keys;
pub(crate) mod random;
pub(crate) mod sign;
pub(crate) mod web;
pub(crate) mod x509;

#[path = "args.rs"]
mod args;
#[path = "globals.rs"]
mod globals;
#[path = "handles.rs"]
mod handles;

pub(crate) use args::{
    accepts, binary_like, buffer_bytes, callback_argument, canonical_encoding, encode_output,
    integer_argument, is_any_buffer, is_view, object_argument, option, string_argument,
    string_bytes, update_data,
};
pub(crate) use globals::{
    get_fips, get_random_values_getter, install_global, secure_heap_used, set_engine, set_fips,
    subtle_getter, web_class_globals, webcrypto, webcrypto_getter,
};
pub(crate) use handles::{attach, with_native, with_variant};

use crate::modules::event_target_shared_vm::{
    install_members, Accessor, AccessorName, Attrs, Key, Member, Method, MethodData,
};
use crate::modules::host_members::define_data;
use crate::{host::NodeHost, modules::js::node_state};
use errors::CryptoError;
use quench_runtime::{BuiltinBrand, HostWeakRoot, RootId, RootedError, Runtime};

use crate::modules::js::{
    arg, call_method, get, is_null, is_nullish, is_string, is_undefined, put, Context, Outcome,
};
pub(crate) use crate::modules::stream_shared_vm::{attempt, inherit};

/// The module's constructors, kept so instances made natively share them.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Class {
    Hash,
    Hmac,
    Cipheriv,
    Decipheriv,
    Sign,
    Verify,
    KeyObject,
    SecretKeyObject,
    PublicKeyObject,
    PrivateKeyObject,
    Ecdh,
    DiffieHellman,
    DiffieHellmanGroup,
    X509Certificate,
    Certificate,
    CryptoKey,
    Crypto,
    SubtleCrypto,
}

impl Class {
    const COUNT: usize = 18;
}

/// The module's fixed roots, retained for the VM's lifetime.
#[derive(Clone, Copy)]
pub(crate) struct Intrinsics {
    /// The private symbol each stateful object keys its handle with.
    handle: RootId,
    /// `kKeyType`: the symbol a KeyObject shows its type under.
    pub(crate) key_type: RootId,
    classes: [RootId; Class::COUNT],
    module: RootId,
    /// The `Crypto` instance `globalThis.crypto` and `crypto.webcrypto` are.
    webcrypto: RootId,
}

quench_runtime::snap_struct!(Intrinsics {
    handle,
    key_type,
    classes,
    module,
    webcrypto
});

/// The native state behind one guest object.
pub(crate) enum Native {
    Cipher(Box<cipher::CipherState>),
    Signer(sign::Signer),
    Key(std::sync::Arc<keys::Key>),
    Ecdh(dh::Ecdh),
    DiffieHellman(dh::DiffieHellman),
    Certificate(x509::Certificate),
    CryptoKey(Box<web::CryptoKeyState>),
}

struct Handle {
    owner: HostWeakRoot,
    native: Native,
}

/// The handle table and the module's intrinsics.
#[derive(Default)]
pub(crate) struct State {
    handles: Vec<Option<Handle>>,
    vacant: Vec<usize>,
    /// Live handles after the last sweep: the table sweeps when it doubles past this.
    live_after_sweep: usize,
    intrinsics: Option<Intrinsics>,
    pub(crate) digests: hash::DigestCache,
    /// The experimental WebCrypto algorithms already warned about.
    pub(crate) experimental_warned: Vec<web::Algorithm>,
}

fn state(c: &mut Context<'_>) -> std::rc::Rc<std::cell::RefCell<crate::host::SharedNodeState>> {
    node_state(c)
}

pub(crate) fn intrinsics(c: &mut Context<'_>) -> Result<Intrinsics, RootedError> {
    if state(c).borrow().modules.crypto.intrinsics.is_none() {
        exports::module(c)?;
    }
    state(c)
        .borrow()
        .modules
        .crypto
        .intrinsics
        .ok_or_else(|| RootedError::host("crypto module is not initialized"))
}

/// Class `class`, once the module is built: every key and key class is the built module's,
/// so a value is no key of a module not yet built.
pub(crate) fn built_class(c: &mut Context<'_>, class: Class) -> Option<RootId> {
    state(c)
        .borrow()
        .modules
        .crypto
        .intrinsics
        .map(|intrinsics| intrinsics.classes[class as usize])
}

pub(crate) fn class(c: &mut Context<'_>, class: Class) -> Outcome {
    Ok(intrinsics(c)?.classes[class as usize])
}

/// The object tables OpenSSL registers algorithm names in.
#[derive(Clone, Copy)]
pub(crate) enum Registry {
    Digests,
    Ciphers,
}

type NameCallback<T> = Option<
    unsafe extern "C" fn(
        *const T,
        *const std::ffi::c_char,
        *const std::ffi::c_char,
        *mut std::ffi::c_void,
    ),
>;

unsafe extern "C" {
    fn EVP_MD_do_all_sorted(
        callback: NameCallback<openssl_sys::EVP_MD>,
        argument: *mut std::ffi::c_void,
    );
    fn EVP_CIPHER_do_all_sorted(
        callback: NameCallback<openssl_sys::EVP_CIPHER>,
        argument: *mut std::ffi::c_void,
    );
}

unsafe extern "C" fn collect_name<T>(
    _: *const T,
    from: *const std::ffi::c_char,
    _: *const std::ffi::c_char,
    names: *mut std::ffi::c_void,
) {
    if from.is_null() {
        return;
    }
    // SAFETY: `names` is the vector `registered_names` passed; `from` is a NUL-terminated name.
    let names = unsafe { &mut *names.cast::<Vec<String>>() };
    names.push(
        unsafe { std::ffi::CStr::from_ptr(from) }
            .to_string_lossy()
            .into_owned(),
    );
}

/// The names a registry holds that `available` accepts, sorted and unique
/// (`getHashes()`, `getCiphers()`).
pub(crate) fn registered_names(
    registry: Registry,
    available: impl Fn(&str) -> bool,
) -> Vec<String> {
    openssl::init();
    let mut names = Vec::<String>::new();
    let argument = (&mut names as *mut Vec<String>).cast();
    // SAFETY: the callback only appends to `names`, which outlives the walk.
    unsafe {
        match registry {
            Registry::Digests => EVP_MD_do_all_sorted(Some(collect_name), argument),
            Registry::Ciphers => EVP_CIPHER_do_all_sorted(Some(collect_name), argument),
        }
    }
    names.retain(|name| available(name));
    names.sort_unstable();
    names.dedup();
    names
}

pub(crate) fn string_array(c: &mut Context<'_>, values: &[String]) -> Outcome {
    let values: Vec<RootId> = values.iter().map(|value| c.string_rooted(value)).collect();
    c.array_rooted(&values)
}

pub(crate) fn buffer(c: &mut Context<'_>, bytes: Vec<u8>) -> Outcome {
    crate::modules::buffer_shared_vm::from_vec(c, bytes)
}

pub(crate) fn array_buffer(c: &mut Context<'_>, bytes: Vec<u8>) -> Outcome {
    let view = c.uint8_array_from_rooted(bytes)?;
    get(c, view, "buffer")
}

/// How an asynchronous operation reports its completion.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Completion {
    /// A thread-pool job's: from the event loop, `callback(null, ...values)` on success.
    Job,
    /// A job reporting success with `callback(undefined, ...values)` (`checkPrime`,
    /// `generatePrime`).
    JobUndefinedError,
    /// `randomInt`'s, from its entropy cache: the next tick, `callback(undefined, value)`.
    NextTick,
}

/// An asynchronous operation's completion: `callback(error)`, or success with `values`.
pub(crate) fn complete_as(
    c: &mut Context<'_>,
    callback: RootId,
    result: Result<Vec<RootId>, RootedError>,
    completion: Completion,
) -> Outcome {
    let mut args = Vec::new();
    match result {
        Ok(values) => {
            args.push(if completion == Completion::Job {
                c.null()
            } else {
                c.undefined()
            });
            args.extend(values);
        }
        Err(error) => args.push(errors::caught(error)?),
    }
    let undefined = c.undefined();
    if completion == Completion::NextTick {
        crate::modules::shared_event_loop::queue_next_tick(c, callback, undefined, &args)?;
    } else {
        args.insert(0, callback);
        crate::modules::timers_shared_vm::set_immediate(c, undefined, &args)?;
    }
    Ok(undefined)
}

pub(crate) fn complete(
    c: &mut Context<'_>,
    callback: RootId,
    result: Result<Vec<RootId>, RootedError>,
) -> Outcome {
    complete_as(c, callback, result, Completion::Job)
}

/// A promise settled with `result`.
pub(crate) fn settled(c: &mut Context<'_>, result: Outcome) -> Outcome {
    let promise = c.pending_promise_rooted()?;
    match result {
        Ok(value) => c.resolve_promise_rooted(promise, value)?,
        Err(error) => {
            let reason = errors::caught(error)?;
            c.reject_promise_rooted(promise, reason)?;
        }
    }
    Ok(promise)
}

// ---- Class construction --------------------------------------------------------------

/// How a class member is installed: assigned on a prototype (enumerable), or declared in a
/// class body (non-enumerable).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Members {
    Assigned,
    Declared,
}

impl Members {
    /// The attributes of a member installed this way: enumerable when assigned, and
    /// configurable for accessors as for methods.
    fn attrs(self) -> Attrs {
        match self {
            Self::Assigned => Attrs::ENUMERABLE,
            Self::Declared => Attrs::HIDDEN,
        }
    }
}

pub(crate) fn define_methods(
    c: &mut Context<'_>,
    target: RootId,
    methods: &[(&str, crate::host::shared_vm::MarkedOperation)],
    members: Members,
) -> Result<(), RootedError> {
    let mut table = Vec::with_capacity(methods.len());
    for &(name, operation) in methods {
        let key = Key::Rooted(c.string_rooted(name));
        table.push(Member::Method(Method::keyed(
            key,
            operation,
            MethodData::Plain,
        )));
    }
    install_members(c, target, &table, members.attrs(), &[])
}

pub(crate) fn define_getters(
    c: &mut Context<'_>,
    target: RootId,
    getters: &[(&str, crate::host::shared_vm::MarkedOperation)],
    members: Members,
) -> Result<(), RootedError> {
    let mut table = Vec::with_capacity(getters.len());
    for &(name, operation) in getters {
        let key = Key::Rooted(c.string_rooted(name));
        table.push(Member::Accessor(Accessor {
            key,
            getter: operation,
            setter: None,
            getter_data: MethodData::Plain,
            setter_data: MethodData::Plain,
            naming: AccessorName::Keyed,
        }));
    }
    install_members(c, target, &table, members.attrs(), &[])
}

/// A constructor whose prototype inherits from `parent`'s (and the constructor from it).
pub(crate) fn subclass(
    c: &mut Context<'_>,
    operation: crate::host::shared_vm::MarkedOperation,
    name: &str,
    parent: RootId,
) -> Outcome {
    let constructor = c.host_constructor_named(operation.id(), name)?;
    inherit(c, constructor, parent)?;
    Ok(constructor)
}

pub(crate) use crate::modules::js::define_to_string_tag as to_string_tag;

/// The receiver as a constructor sees it: `this` under `new`, else a fresh instance (the
/// legacy factories `Hash(...)` and friends allow calls without `new`).
pub(crate) fn construct_if_called(
    c: &mut Context<'_>,
    this: RootId,
    class_id: Class,
    args: &[RootId],
) -> Result<Option<RootId>, RootedError> {
    if c.new_target_rooted().is_some() {
        return Ok(None);
    }
    let constructor = class(c, class_id)?;
    if c.is_object_rooted(this)? && c.instance_of_rooted(this, constructor)? {
        return Ok(None);
    }
    c.construct_rooted(constructor, constructor, args).map(Some)
}

/// An alias's getter: the function it names.
pub(crate) fn alias_get(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    c.host_function_data()
}

/// An alias or lazy property setter: an own data property replaces the accessor.
pub(crate) fn alias_set(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let name = c.host_function_data()?;
    let value = arg(c, args, 0);
    define_data(c, this, &[(Key::Rooted(name), value)], Attrs::ENUMERABLE)?;
    Ok(c.undefined())
}
