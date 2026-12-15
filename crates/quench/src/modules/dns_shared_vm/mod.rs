//! `cares_wrap`'s resolver half (src/cares_wrap.cc `ChannelWrap`/`QueryReqWrap`) for hosts
//! without the linked c-ares: queries run the DNS exchange on their own threads, as c-ares
//! runs them beside the event loop. Completions return through a queue the event loop
//! drains, calling each request's `oncomplete` like Node's `ReqWrap::MakeCallback`.
//! `cares_binding` owns the binding object and its address lookups.

mod answers;
mod deliver;
mod install;
mod requests;
mod settings;
mod system;
mod transport;
mod wire;

use crate::modules::event_target_shared_vm::{Attr, Attrs, DataValue, Key, Member, install_members};
use crate::host::NodeHost;
use crate::modules::js::{Context, FOURTH_ARGUMENT, THIRD_ARGUMENT, arg, node_state};
use answers::{Answer, Item, QUERIES, QueryKind, Reply, Status};
use quench_runtime::{RootId, RootedError, Value};
use requests::{Completion, Completions, Pending, push};
use std::collections::HashMap;
use std::net::IpAddr;
use system::Source;
use transport::Config;

pub(crate) use deliver::drain;
pub(crate) use install::install_channel;
pub(crate) use settings::{get_servers, set_local_address, set_servers};

/// ada's IDNA input limit (`max_domain_input_bytes`).
const MAX_DOMAIN_INPUT_BYTES: usize = 16384;
/// The settings a `ChannelWrap` takes: timeout, tries and maximum timeout.
const CHANNEL_SETTINGS: usize = 3;

/// This VM's in-flight requests and resolver channels.
#[derive(Default)]
pub(crate) struct State {
    next_id: u64,
    pending: HashMap<u64, Pending>,
    channels: HashMap<u64, Config>,
    completions: Completions,
}

impl State {
    fn allocate(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id
    }

    /// Forget guest handles when the VM heap is replaced; in-flight results are dropped.
    pub(crate) fn reset(&mut self) {
        *self = Self::default();
    }
}

fn state(c: &mut Context<'_>) -> std::rc::Rc<std::cell::RefCell<crate::host::SharedNodeState>> {
    node_state(c)
}

pub(crate) fn has_work(
    shared_state: &std::rc::Rc<std::cell::RefCell<crate::host::SharedNodeState>>,
) -> bool {
    !shared_state
        .borrow()
        .modules
        .dns_channels
        .pending
        .is_empty()
}

/// Event-loop source: deliver finished queries.
pub(crate) fn poll(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
    shared_state: &std::rc::Rc<std::cell::RefCell<crate::host::SharedNodeState>>,
) -> Result<bool, String> {
    let ready = {
        let state = shared_state.borrow();
        !state.modules.dns_channels.pending.is_empty()
            && !state
                .modules
                .dns_channels
                .completions
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .is_empty()
    };
    if !ready {
        return Ok(false);
    }
    crate::modules::process_shared_vm::deliver_each(
        runtime,
        program,
        crate::host::shared_vm::operation!("caresDrain"),
    )
}

fn int32(c: &mut Context<'_>, args: &[RootId], index: usize) -> Result<i32, RootedError> {
    let value = arg(c, args, index);
    let number = c.to_number(value)?;
    Ok(quench_runtime::units::to_int32(number))
}

fn text(c: &mut Context<'_>, args: &[RootId], index: usize) -> Result<String, RootedError> {
    let value = arg(c, args, index);
    c.to_string(value)
}

/// The private slot a ChannelWrap keeps its channel id in, and the registry releasing it.
fn channel_slot(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    crate::host::shared_vm::commonjs::cached_native_binding(c, "\0dns:channel-slot", |c| {
        Ok(c.private_symbol_rooted(Some("kChannel")))
    })
}

fn channel_registry(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    crate::host::shared_vm::commonjs::cached_native_binding(c, "\0dns:channel-registry", |c| {
        let release = c.host_function(crate::host::shared_vm::operation!("caresChannelRelease"))?;
        let global = c.global_root()?;
        let key = c.string_rooted("FinalizationRegistry");
        let registry = c.get_property_rooted(global, key)?;
        c.construct_rooted(registry, registry, &[release])
    })
}

/// `new ChannelWrap(timeout, tries, maxTimeout)`.
/// Its settings are checked here and its channel made at the first call on it (`on_channel`):
/// a resolver a module makes as it loads (`dns.defaultResolver`) then holds no channel, which
/// a startup snapshot could not keep.
pub(crate) fn channel_construct(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    for index in 0..CHANNEL_SETTINGS {
        int32(c, args, index)?;
    }
    let settings: Vec<RootId> = (0..CHANNEL_SETTINGS)
        .map(|index| arg(c, args, index))
        .collect();
    let pending = c.array_rooted(&settings)?;
    let slot = channel_slot(c)?;
    install_members(
        c,
        this,
        &[
            Member::Data(Key::Rooted(slot), DataValue::Capture(0)),
        ],
        Attrs::of(&[Attr::Writable]),
        &[pending],
    )?;
    Ok(this)
}

/// The id of the channel `this` wraps, made from its settings at the first call.
fn channel_of(c: &mut Context<'_>, this: RootId) -> Result<Option<RootId>, RootedError> {
    let slot = channel_slot(c)?;
    let held = c.get_property_rooted(this, slot)?;
    if c.rooted_value(held).and_then(Value::as_number).is_some() {
        return Ok(Some(held));
    }
    if !c.is_array_rooted(held)? {
        return Ok(None);
    }
    let settings = c.array_like_values_rooted(held)?;
    let undefined = c.undefined();
    let id = channel(c, undefined, &settings)?;
    install_members(
        c,
        this,
        &[
            Member::Data(Key::Rooted(slot), DataValue::Capture(0)),
        ],
        Attrs::of(&[Attr::Writable]),
        &[id],
    )?;
    let registry = channel_registry(c)?;
    let key = c.string_rooted("register");
    let register = c.get_property_rooted(registry, key)?;
    c.call_rooted(register, registry, &[this, id])?;
    Ok(Some(id))
}

/// `operation(channelId, ...args)` for the ChannelWrap receiver.
fn on_channel(
    c: &mut Context<'_>,
    this: RootId,
    prefix: &[RootId],
    args: &[RootId],
    operation: fn(&mut Context<'_>, RootId, &[RootId]) -> Result<RootId, RootedError>,
) -> Result<RootId, RootedError> {
    let Some(id) = channel_of(c, this)? else {
        let error = c.type_error_rooted("Illegal invocation")?;
        return Err(c.throw(error));
    };
    let mut arguments = vec![id];
    arguments.extend_from_slice(prefix);
    arguments.extend_from_slice(args);
    let undefined = c.undefined();
    operation(c, undefined, &arguments)
}

pub(crate) fn channel_query(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let kind = c.host_function_data()?;
    on_channel(c, this, &[kind], args, query)
}

pub(crate) fn channel_get_servers(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    on_channel(c, this, &[], args, get_servers)
}

pub(crate) fn channel_set_servers(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    on_channel(c, this, &[], args, set_servers)
}

pub(crate) fn channel_set_local_address(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    on_channel(c, this, &[], args, set_local_address)
}

pub(crate) fn channel_cancel(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    on_channel(c, this, &[], args, cancel)
}

/// Node's `ada::idna::to_ascii`: ASCII input lowercases; other input maps through UTS 46;
/// failure is the empty name.
fn to_ascii(name: &str) -> String {
    if name.len() > MAX_DOMAIN_INPUT_BYTES {
        return String::new();
    }
    if name.is_ascii() {
        return name.to_ascii_lowercase();
    }
    idna::domain_to_ascii(name).unwrap_or_default()
}

/// Track `request` until its outcome arrives.
fn register(
    c: &mut Context<'_>,
    request: RootId,
    channel: u64,
) -> Result<(u64, Completions), RootedError> {
    let request = c.retain(request)?;
    let shared = state(c);
    let mut shared = shared.borrow_mut();
    let id = shared.modules.dns_channels.allocate();
    shared
        .modules
        .dns_channels
        .pending
        .insert(id, Pending { request, channel });
    shared.poll_on(crate::host::node_host::PollSlot::Dns, poll);
    Ok((id, shared.modules.dns_channels.completions.clone()))
}

/// `canonicalizeIP(ip)`: libuv's text for a parsed address, otherwise undefined.
pub(crate) fn canonicalize_ip(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let ip = text(c, args, 0)?;
    Ok(match system::parse_ip(&ip) {
        Some(address) => c.string_rooted(&system::ip_text(address)),
        None => c.undefined(),
    })
}

/// `convertIpv6StringToBuffer(ip)`: the address's sixteen bytes as a Buffer.
pub(crate) fn ipv6_buffer(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let ip = text(c, args, 0)?;
    let Some(IpAddr::V6(address)) = system::parse_ip(&ip).filter(IpAddr::is_ipv6) else {
        let error = c.error_rooted("Invalid IPv6 address")?;
        return Err(c.throw(error));
    };
    let view = c.uint8_array_rooted(&address.octets())?;
    let key = c.string_rooted("buffer");
    let buffer = c.get_property_rooted(view, key)?;
    let constructor = crate::modules::buffer_shared_vm::fast_buffer_constructor(c)?;
    c.construct_rooted(constructor, constructor, &[buffer])
}

/// `strerror(code)`.
pub(crate) fn strerror(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let code = int32(c, args, 0)?;
    Ok(c.string_rooted(answers::strerror(code)))
}

/// `native.channel(timeout, tries, maxTimeout)`: a new channel's id.
pub(crate) fn channel(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let config = Config::new(
        int32(c, args, 0)?,
        int32(c, args, 1)?,
        int32(c, args, THIRD_ARGUMENT)?,
    );
    let shared = state(c);
    let mut shared = shared.borrow_mut();
    let id = shared.modules.dns_channels.allocate();
    shared.modules.dns_channels.channels.insert(id, config);
    Ok(c.number(id as f64))
}

fn channel_id(c: &mut Context<'_>, args: &[RootId]) -> Result<u64, RootedError> {
    let value = arg(c, args, 0);
    c.rooted_value(value)
        .and_then(Value::as_number)
        .map(|id| id as u64)
        .ok_or_else(|| RootedError::host("Illegal invocation"))
}

fn with_channel<T>(
    c: &mut Context<'_>,
    args: &[RootId],
    use_config: impl FnOnce(&mut Config) -> T,
) -> Result<T, RootedError> {
    let id = channel_id(c, args)?;
    let shared = state(c);
    let mut shared = shared.borrow_mut();
    let config = shared
        .modules
        .dns_channels
        .channels
        .get_mut(&id)
        .ok_or_else(|| RootedError::host("released DNS channel"))?;
    Ok(use_config(config))
}

/// `native.release(id)`: the channel object was collected.
pub(crate) fn channel_release(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let id = channel_id(c, args)?;
    state(c)
        .borrow_mut()
        .modules
        .dns_channels
        .channels
        .remove(&id);
    Ok(c.undefined())
}

/// `native.query(channel, kind, req, name)`: 0 once sent, or a libuv error code.
type QueryJob = Box<dyn FnOnce() -> Result<Reply, Status> + Send>;

/// The resolver work for one query; `None` when a reverse query names no literal address
/// (`ReverseTraits::Send`).
fn query_job(config: Config, kind: QueryKind, name: &str) -> Option<QueryJob> {
    if kind == QueryKind::Reverse {
        let address = system::parse_ip(name)?;
        return Some(Box::new(move || reverse(&config, address)));
    }
    let name = to_ascii(name);
    Some(Box::new(move || resolve(&config, &name, kind)))
}

pub(crate) fn query(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let channel = channel_id(c, args)?;
    let kind = usize::try_from(int32(c, args, 1)?)
        .ok()
        .and_then(|index| QUERIES.get(index))
        .map(|(_, kind)| *kind)
        .ok_or_else(|| RootedError::host("unknown DNS query"))?;
    let request = arg(c, args, THIRD_ARGUMENT);
    let name = text(c, args, FOURTH_ARGUMENT)?;
    let config = with_channel(c, args, |config| config.clone())?;
    let Some(job) = query_job(config, kind, &name) else {
        return Ok(c.number(f64::from(system::uv_code("EINVAL"))));
    };
    let (id, completions) = register(c, request, channel)?;
    // The loop's wake descriptor ends its idle wait when this query's completion lands.
    let wake = crate::modules::napi::thread_wake()
        .map_err(|error| RootedError::host(error.to_string()))?;
    std::thread::Builder::new()
        .name("quench-dns".to_owned())
        .spawn(move || {
            push(
                &completions,
                Completion {
                    request: id,
                    outcome: job(),
                },
            );
            crate::modules::napi::notify_wake(&wake);
        })
        .map_err(|error| RootedError::host(error.to_string()))?;
    Ok(c.number(0.0))
}

fn resolve(config: &Config, name: &str, kind: QueryKind) -> Result<Reply, Status> {
    let response = transport::query(config, name, kind.record_type())?;
    if let Some(status) = Status::of_response(&response) {
        return Err(status);
    }
    answers::project(kind, &response)
}

/// `ares_gethostbyaddr`: the configured sources in order; DNS failures fall through.
fn reverse(config: &Config, address: IpAddr) -> Result<Reply, Status> {
    for source in system::lookup_order() {
        match source {
            Source::Hosts => {
                if let Some(names) = system::hosts_reverse(address) {
                    let items = names
                        .into_iter()
                        .map(|name| Some(Item::Text(name)))
                        .collect();
                    return Ok(Reply {
                        answer: Answer::List(items),
                        ttls: None,
                    });
                }
            }
            Source::Dns => {
                if let Ok(reply) =
                    resolve(config, &system::reverse_name(address), QueryKind::Reverse)
                {
                    return Ok(reply);
                }
            }
        }
    }
    Err(Status::NotFound)
}

/// `cancel()`: every in-flight query on the channel completes with ECANCELLED; their
/// exchanges finish unobserved.
pub(crate) fn cancel(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let id = channel_id(c, args)?;
    let shared = state(c);
    let shared = shared.borrow();
    let mut requests: Vec<u64> = shared
        .modules
        .dns_channels
        .pending
        .iter()
        .filter(|(_, pending)| pending.channel == id)
        .map(|(request, _)| *request)
        .collect();
    requests.sort_unstable();
    for request in requests {
        push(
            &shared.modules.dns_channels.completions,
            Completion {
                request,
                outcome: Err(Status::Cancelled),
            },
        );
    }
    Ok(c.undefined())
}
