//! Native stateful hash handles used by the unmodified SDK hash.js policy.
//! Only weak VM identities are stored here. Fetched Md/context owners never
//! point into guest memory, and input views are consumed during each update.
use super::{
    crypto_digest::{Digest, DigestError},
    crypto_digest_error::{self as errors, Operation},
    crypto_digest_state::{HashState, HmacState},
};
use crate::host::NodeHost;
use crate::host::shared_vm::{MarkedOperation, marked_operation};
use crate::modules::event_target_shared_vm::{
    Attr, Attrs, DataValue, Key, Member, Method, MethodData, install_members,
};
use crate::modules::js::{
    Context, EIGHTH_ARGUMENT, FIFTH_ARGUMENT, FOURTH_ARGUMENT, SEVENTH_ARGUMENT, THIRD_ARGUMENT,
    node_state,
};
use quench_runtime::{CollectionContext, HostWeakRoot, RootId, RootedError, Runtime};
use std::sync::Arc;
#[derive(Default)]
pub(crate) struct State {
    handles: Vec<Option<Handle>>,
    free: Vec<usize>,
}
struct Handle {
    identity: HostWeakRoot,
    value: Value,
}
enum Value {
    Hash(HashState),
    Hmac(Option<HmacState>),
}

fn fail(c: &mut Context<'_>, message: &str) -> RootedError {
    match c.type_error_rooted(message) {
        Ok(root) => c.throw(root),
        Err(error) => error,
    }
}
fn string(c: &mut Context<'_>, value: RootId) -> Result<String, RootedError> {
    c.string_text(value)?
        .ok_or_else(|| fail(c, "Native hash algorithm must be a string"))
}
fn length(c: &mut Context<'_>, value: Option<RootId>) -> Result<Option<usize>, RootedError> {
    let Some(value) = value
        .and_then(|root| c.rooted_value(root))
        .filter(|value| !value.is_undefined())
    else {
        return Ok(None);
    };
    value
        .as_number()
        .filter(|n| n.is_finite() && *n >= 0.0 && *n <= u32::MAX as f64 && n.fract() == 0.0)
        .map(|n| Some(n as usize))
        .ok_or_else(|| fail(c, "Native hash output length must be uint32"))
}
fn options(
    c: &mut Context<'_>,
    args: &[RootId],
    first: usize,
) -> Result<(Option<Vec<u8>>, Option<Vec<u8>>), RootedError> {
    let mut result = [None, None];
    for (index, output) in result.iter_mut().enumerate() {
        if let Some(root) = args.get(first + index).copied() {
            if !c
                .rooted_value(root)
                .is_some_and(|value| value.is_undefined())
            {
                *output = Some(
                    c.bytes_prefix_rooted(root, usize::MAX)
                        .ok_or_else(|| fail(c, "Native hash customization must be a byte view"))?,
                );
            }
        }
    }
    let [function_name, customization] = result;
    Ok((function_name, customization))
}
pub(crate) fn input(
    c: &mut Context<'_>,
    value: RootId,
    encoding: Option<RootId>,
) -> Result<Vec<u8>, RootedError> {
    if let Some(units) = c.string_code_units(value)? {
        let encoding = encoding
            .and_then(|root| c.string_text(root).ok().flatten())
            .and_then(|text| super::buffer_codec::canonical_encoding(&text))
            .unwrap_or("utf8");
        return Ok(super::buffer_codec::encode_units(&units, encoding));
    }
    c.bytes_prefix_rooted(value, usize::MAX)
        .ok_or_else(|| fail(c, "Native hash input must be a string or byte view"))
}
fn output(
    c: &mut Context<'_>,
    bytes: &[u8],
    encoding: Option<RootId>,
) -> Result<RootId, RootedError> {
    let encoding = encoding
        .and_then(|root| c.string_text(root).ok().flatten())
        .and_then(|text| super::buffer_codec::canonical_encoding(&text));
    if let Some(encoding) = encoding {
        let units = super::buffer_codec::decode_units_limited(
            bytes,
            encoding,
            Context::MAX_STRING_CODE_UNITS,
        )
        .ok_or_else(|| {
            match c
                .range_error_rooted("Cannot create a string longer than the maximum string length")
            {
                Ok(root) => c.throw(root),
                Err(error) => error,
            }
        })?;
        return Ok(c.string_units_rooted(&units));
    }
    super::buffer_shared_vm::from_bytes(c, bytes)
}
fn index(c: &mut Context<'_>, receiver: RootId) -> Result<usize, RootedError> {
    if c.is_object_rooted(receiver)? {
        let key = c.host_function_data()?;
        // Host-private reads are own-only and do not forward through proxies.
        let slot = c.get_property_rooted(receiver, key)?;
        if let Some(index) = c.rooted_value(slot).and_then(|value| value.as_number()) {
            return Ok(index as usize);
        }
    }
    Err(fail(c, "Invalid native hash receiver"))
}
fn register(c: &mut Context<'_>, receiver: RootId, value: Value) -> Result<RootId, RootedError> {
    let identity = c.host_weak_root(receiver)?;
    let shared = node_state(c);
    let index = {
        let mut shared = shared.borrow_mut();
        let state = &mut *shared.modules.crypto_hashes;
        let handle = Some(Handle { identity, value });
        match state.free.pop() {
            Some(index) => {
                state.handles[index] = handle;
                index
            }
            None => {
                let index = state.handles.len();
                state.handles.push(handle);
                index
            }
        }
    };
    let key = c.host_function_data()?;
    let slot = c.number(index as f64);
    let slot_member = Member::Data(Key::Rooted(key), DataValue::Capture(0));
    if let Err(error) = install_members(c, receiver, &[slot_member], Attrs::of(&[]), &[slot]) {
        shared.borrow_mut().modules.crypto_hashes.handles[index] = None;
        shared.borrow_mut().modules.crypto_hashes.free.push(index);
        c.release_host_weak_root(identity);
        return Err(error);
    }
    Ok(receiver)
}
fn resolve(
    c: &mut Context<'_>,
    name: &str,
    cached_id: Option<RootId>,
) -> Result<(Arc<Digest>, i32), DigestError> {
    let shared = node_state(c);
    let id = cached_id
        .and_then(|root| c.rooted_value(root))
        .and_then(|value| value.as_number())
        .filter(|n| n.fract() == 0.0 && *n >= i32::MIN as f64 && *n <= i32::MAX as f64)
        .map(|n| n as i32);
    let mut state = shared.borrow_mut();
    state.modules.crypto_secret_jobs.digests.resolve_cached(
        name,
        id,
        super::crypto_provider_shared_vm::fips_generation,
    )
}
fn cache(
    c: &mut Context<'_>,
    name: &str,
    id: i32,
    cache: Option<RootId>,
) -> Result<(), RootedError> {
    if let Some(cache) = cache {
        if c.rooted_value(cache)
            .is_some_and(|value| value.is_undefined())
        {
            return Ok(());
        }
        let key = c.string_rooted(name);
        let value = c.number(f64::from(id));
        if !c.set_property_rooted(cache, key, value, cache)? {
            return Err(fail(c, "Digest cache rejected native alias"));
        }
    }
    Ok(())
}
pub(crate) fn create_hash(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let Some(algorithm) = args.first().copied() else {
        return Err(fail(c, "Native hash algorithm missing"));
    };
    let output_length = length(c, args.get(1).copied())?;
    let state = if c.is_object_rooted(algorithm)? {
        let index = index(c, algorithm)?;
        let shared = node_state(c);
        let result = match &shared.borrow().modules.crypto_hashes.handles[index]
            .as_ref()
            .expect("live hash slot")
            .value
        {
            Value::Hash(state) => state.copy(output_length),
            Value::Hmac(..) => return Err(fail(c, "Invalid native hash copy source")),
        };
        result.map_err(|error| errors::throw(c, Operation::Hash, error))?
    } else {
        let name = string(c, algorithm)?;
        let (digest, id) = resolve(c, &name, args.get(THIRD_ARGUMENT).copied())
            .map_err(|error| errors::throw(c, Operation::Hash, error))?;
        cache(c, &name, id, args.get(FOURTH_ARGUMENT).copied())?;
        let (function_name, customization) = options(c, args, FIFTH_ARGUMENT)?;
        HashState::new(
            digest,
            output_length,
            function_name.as_deref(),
            customization.as_deref(),
        )
        .map_err(|error| errors::throw(c, Operation::Hash, error))?
    };
    register(c, receiver, Value::Hash(state))
}
pub(crate) fn create_hmac(
    c: &mut Context<'_>,
    receiver: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    register(c, receiver, Value::Hmac(None))
}
pub(crate) fn init_hmac(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let index = index(c, receiver)?;
    let missing = c.undefined();
    let name = string(c, args.first().copied().unwrap_or(missing))?;
    let key =
        super::crypto_key_shared_vm::secret_bytes(c, args.get(1).copied().unwrap_or(missing))?;
    let digest = Digest::fetch(&name)
        .map(Arc::new)
        .map_err(|error| errors::throw(c, Operation::Hmac(&name), error))?;
    let result = HmacState::new(digest, &key);
    let state = result.map_err(|error| errors::throw(c, Operation::Hmac(&name), error))?;
    let shared = node_state(c);
    let mut state_ref = shared.borrow_mut();
    let handle = state_ref.modules.crypto_hashes.handles[index]
        .as_mut()
        .expect("live hash slot");
    if !matches!(handle.value, Value::Hmac(_)) {
        drop(state_ref);
        return Err(fail(c, "Invalid native Hmac receiver"));
    }
    handle.value = Value::Hmac(Some(state));
    Ok(c.undefined())
}
pub(crate) fn update(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let missing = c.undefined();
    let bytes = input(
        c,
        args.first().copied().unwrap_or(missing),
        args.get(1).copied(),
    )?;
    if bytes.len() > i32::MAX as usize {
        let root = c.range_error_rooted("data is too long")?;
        return Err(c.throw(root));
    }
    let index = index(c, receiver)?;
    let shared = node_state(c);
    let result = match &mut shared.borrow_mut().modules.crypto_hashes.handles[index]
        .as_mut()
        .expect("live hash slot")
        .value
    {
        Value::Hash(state) => state.update(&bytes),
        Value::Hmac(Some(state)) => state.update(&bytes),
        Value::Hmac(None) => Ok(false),
    };
    let result = result.map_err(|error| errors::throw(c, Operation::Hash, error))?;
    Ok(c.boolean(result))
}
pub(crate) fn digest(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let index = index(c, receiver)?;
    let shared = node_state(c);
    let result = match &mut shared.borrow_mut().modules.crypto_hashes.handles[index]
        .as_mut()
        .expect("live hash slot")
        .value
    {
        Value::Hash(state) => state.digest(),
        Value::Hmac(Some(state)) => state.digest(),
        Value::Hmac(None) => Ok(Vec::new()),
    };
    let bytes = result.map_err(|error| errors::throw(c, Operation::Hash, error))?;
    output(c, &bytes, args.first().copied())
}
pub(crate) fn one_shot(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let missing = c.undefined();
    let arg = |i: usize| args.get(i).copied().unwrap_or(missing);
    let name = string(c, arg(0))?;
    let (digest, id) =
        resolve(c, &name, Some(arg(1))).map_err(|error| one_shot_error(c, &name, error))?;
    cache(c, &name, id, Some(arg(THIRD_ARGUMENT)))?;
    let input = input(c, arg(FOURTH_ARGUMENT), None)?;
    let output_length = length(c, Some(arg(SEVENTH_ARGUMENT)))?;
    let (function_name, customization) = options(c, args, EIGHTH_ARGUMENT)?;
    let mut state = HashState::new(
        digest,
        output_length,
        function_name.as_deref(),
        customization.as_deref(),
    )
    .map_err(|error| one_shot_error(c, &name, error))?;
    state
        .update(&input)
        .map_err(|error| one_shot_error(c, &name, error))?;
    let bytes = state
        .digest()
        .map_err(|error| one_shot_error(c, &name, error))?;
    output(c, &bytes, Some(arg(FIFTH_ARGUMENT)))
}
fn one_shot_error(c: &mut Context<'_>, name: &str, error: DigestError) -> RootedError {
    let message = match error {
        DigestError::Unsupported => format!("Digest method {name} is not supported"),
        DigestError::InvalidLength { actual, .. } => {
            format!("Output length {actual} is invalid for {name}, which does not support XOF")
        }
        other => return errors::throw(c, Operation::Hash, other),
    };
    match c.error_rooted(&message) {
        Ok(root) => c.throw(root),
        Err(error) => error,
    }
}
/// The native handle classes: name, constructor operation and prototype methods.
const CLASSES: [(&str, MarkedOperation, &[(&str, MarkedOperation)]); 2] = [
    (
        "Hash",
        marked_operation!("cryptoNativeHashNew"),
        &[
            ("update", marked_operation!("cryptoNativeHashUpdate")),
            ("digest", marked_operation!("cryptoNativeHashDigest")),
        ],
    ),
    (
        "Hmac",
        marked_operation!("cryptoNativeHmacNew"),
        &[
            ("init", marked_operation!("cryptoNativeHmacInit")),
            ("update", marked_operation!("cryptoNativeHashUpdate")),
            ("digest", marked_operation!("cryptoNativeHashDigest")),
        ],
    ),
];
/// A class whose instances and methods share the slot key as function data.
fn class(
    c: &mut Context<'_>,
    slot_key: RootId,
    name: &'static str,
    operation: MarkedOperation,
    methods: &[(&'static str, MarkedOperation)],
) -> Result<RootId, RootedError> {
    let constructor = c.host_constructor_with_data(operation.id(), slot_key)?;
    let text = c.string_rooted(name);
    let name_member = Member::Data(Key::Name("name"), DataValue::Capture(0));
    install_members(c, constructor, &[name_member], Attrs::CONFIGURABLE, &[text])?;
    let prototype = c.object_rooted()?;
    let members: Vec<Member> = methods
        .iter()
        .map(|&(name, operation)| {
            Member::Method(Method::named(name, operation, MethodData::Capture(0)))
        })
        .collect();
    install_members(c, prototype, &members, Attrs::ENUMERABLE, &[slot_key])?;
    let constructor_member = Member::Data(Key::Name("constructor"), DataValue::Capture(0));
    install_members(
        c,
        prototype,
        &[constructor_member],
        Attrs::HIDDEN,
        &[constructor],
    )?;
    let prototype_member = Member::Data(Key::Name("prototype"), DataValue::Capture(0));
    let writable = Attrs::of(&[Attr::Writable]);
    install_members(c, constructor, &[prototype_member], writable, &[prototype])?;
    Ok(constructor)
}
pub(crate) fn install(c: &mut Context<'_>, binding: RootId) -> Result<(), RootedError> {
    let slot_key = c.private_symbol_rooted(Some("nativeHashSlot"));
    for (name, operation, methods) in CLASSES {
        let constructor = class(c, slot_key, name, operation, methods)?;
        let member = Member::Data(Key::Name(name), DataValue::Capture(0));
        install_members(c, binding, &[member], Attrs::ENUMERABLE, &[constructor])?;
    }
    let one_shot = Member::Method(Method::named(
        "oneShotDigest",
        marked_operation!("cryptoNativeOneShotDigest"),
        MethodData::Plain,
    ));
    install_members(c, binding, &[one_shot], Attrs::ENUMERABLE, &[])
}
/// The hash portion of the native crypto binding, independent of TLS and stream policy.
pub(crate) fn binding(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> {
    crate::host::shared_vm::commonjs::cached_native_binding(c, "\0binding:crypto/hash", |c| {
        let binding = c.object_rooted()?;
        install(c, binding)?;
        Ok(binding)
    })
}

impl crate::host::Teardown for State {
    fn teardown(runtime: &mut Runtime<NodeHost>) {
        let shared = runtime.host_mut().shared_state();
        let state = std::mem::take(&mut *shared.borrow_mut().modules.crypto_hashes);
        for handle in state.handles.into_iter().flatten() {
            runtime.release_host_weak_root(handle.identity);
        }
    }

    fn prune_at_collection(context: &mut CollectionContext<'_>) {
        let shared = node_state(context);
        let mut shared = shared.borrow_mut();
        let state = &mut *shared.modules.crypto_hashes;
        for (index, slot) in state.handles.iter_mut().enumerate() {
            if slot
                .as_ref()
                .is_some_and(|handle| !context.host_weak_root_is_live(handle.identity))
            {
                let handle = slot.take().expect("collected hash slot");
                state.free.push(index);
                context.release_host_weak_root(handle.identity);
            }
        }
        if state.free.len() == state.handles.len() {
            state.handles.clear();
            state.free.clear();
        }
    }
}

crate::host::startup_snapshot::snap_empty!(State { handles, free } "a hash");

#[cfg(test)]
#[path = "crypto_hash_shared_vm_tests.rs"]
mod tests;
