//! Native getaddrinfo subset of cares_wrap. Deliberately no ChannelWrap facade.
use crate::host::{NodeHost, SharedNodeState};
use crate::modules::event_target_shared_vm::{
    Attrs, DataValue, Key, Member, install_members,
};
use crate::modules::js::{Context, FIFTH_ARGUMENT, FOURTH_ARGUMENT, THIRD_ARGUMENT, node_state};
use quench_runtime::{RootId, RootedError, Value};
use std::cell::RefCell;
use std::sync::mpsc;
#[path = "dns_backend.rs"]
mod backend;
#[path = "dns_service_backend.rs"]
mod service_backend;
#[path = "dns_uv_error.rs"]
mod uv_error;
const DNS_ORDER_VERBATIM: i32 = 0;
const DNS_ORDER_IPV4_FIRST: i32 = 1;
const DNS_ORDER_IPV6_FIRST: i32 = 2;
/// The `family` a `dns.lookup` call passes for IPv4, as `net` names it.
const FAMILY_V4: i32 = super::net_config::IPV4_FAMILY as i32;
/// The `family` a `dns.lookup` call passes for IPv6, as `net` names it.
const FAMILY_V6: i32 = super::net_config::IPV6_FAMILY as i32;
/// `getaddrinfo(req, hostname, family, hints, order)` takes five arguments.
const GETADDRINFO_ARITY: usize = FIFTH_ARGUMENT + 1;
/// The `family` argument of `getaddrinfo`.
const FAMILY_ARG: usize = THIRD_ARGUMENT;
/// The `hints` argument of `getaddrinfo`.
const HINTS_ARG: usize = FOURTH_ARGUMENT;
/// The `order` argument of `getaddrinfo`.
const ORDER_ARG: usize = FIFTH_ARGUMENT;
/// `getnameinfo(req, address, port)` takes three arguments.
const GETNAMEINFO_ARITY: usize = THIRD_ARGUMENT + 1;
/// The `port` argument of `getnameinfo`.
const PORT_ARG: usize = THIRD_ARGUMENT;
enum Completion {
    Addresses(Result<Vec<std::net::IpAddr>, backend::ResolveError>),
    Name(Result<service_backend::NameInfo, backend::ResolveError>),
}
pub(crate) struct Pending {
    request: RootId,
    async_id: u64,
    receiver: mpsc::Receiver<Completion>,
}
#[derive(Default)]
pub(crate) struct State {
    array_factory: Option<RootId>,
    pending: Vec<Pending>,
}
impl State {
    pub(crate) fn has_work(&self) -> bool {
        !self.pending.is_empty()
    }
}
/// The address-family and DNS order constants.
const CONSTANTS: [Member; 9] = [
    Member::Data(Key::Name("AF_INET"), DataValue::Number(libc::AF_INET as f64)),
    Member::Data(Key::Name("AF_INET6"), DataValue::Number(libc::AF_INET6 as f64)),
    Member::Data(Key::Name("AF_UNSPEC"), DataValue::Number(libc::AF_UNSPEC as f64)),
    Member::Data(Key::Name("AI_ADDRCONFIG"), DataValue::Number(libc::AI_ADDRCONFIG as f64)),
    Member::Data(Key::Name("AI_ALL"), DataValue::Number(libc::AI_ALL as f64)),
    Member::Data(Key::Name("AI_V4MAPPED"), DataValue::Number(libc::AI_V4MAPPED as f64)),
    Member::Data(Key::Name("DNS_ORDER_VERBATIM"), DataValue::Number(DNS_ORDER_VERBATIM as f64)),
    Member::Data(Key::Name("DNS_ORDER_IPV4_FIRST"), DataValue::Number(DNS_ORDER_IPV4_FIRST as f64)),
    Member::Data(Key::Name("DNS_ORDER_IPV6_FIRST"), DataValue::Number(DNS_ORDER_IPV6_FIRST as f64)),
];

pub(crate) fn module(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    let object = c.object_rooted()?;
    let factory = c.host_function(crate::host::shared_vm::operation!("dnsAddressArray"))?;
    let factory = c.retain(factory)?;
    node_state(c).borrow_mut().modules.dns.array_factory = Some(factory);
    let request = c.host_constructor(crate::host::shared_vm::operation!("dnsRequestConstruct"))?;
    let getaddrinfo = c.host_function(crate::host::shared_vm::operation!("dnsGetAddrInfo"))?;
    let name_request = c.host_constructor(crate::host::shared_vm::operation!("dnsRequestConstruct"))?;
    let getnameinfo = c.host_function(crate::host::shared_vm::operation!("dnsGetNameInfo"))?;
    let lookups = [
        Member::Data(Key::Name("GetAddrInfoReqWrap"), DataValue::Capture(0)),
        Member::Data(Key::Name("getaddrinfo"), DataValue::Capture(1)),
        Member::Data(Key::Name("GetNameInfoReqWrap"), DataValue::Capture(2)),
        Member::Data(Key::Name("getnameinfo"), DataValue::Capture(3)),
    ];
    install_members(
        c,
        object,
        &lookups,
        Attrs::ENUMERABLE,
        &[request, getaddrinfo, name_request, getnameinfo],
    )?;
    install_members(c, object, &CONSTANTS, Attrs::ENUMERABLE, &[])?;
    super::dns_shared_vm::install_channel(c, object)?;
    Ok(object)
}
pub(crate) fn address_array(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    c.array_rooted(args)
}
pub(crate) fn construct(
    c: &mut Context<'_>,
    receiver: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    // Native constructor receiver is allocated by runtime, preserving subclass prototype.
    let _ = c;
    Ok(receiver)
}
fn integer(c: &Context<'_>, value: RootId) -> Result<i32, RootedError> {
    c.rooted_value(value)
        .and_then(Value::as_number)
        .filter(|n| {
            n.is_finite() && n.fract() == 0.0 && *n >= i32::MIN as f64 && *n <= i32::MAX as f64
        })
        .map(|n| n as i32)
        .ok_or_else(|| RootedError::host("invalid cares_wrap integer argument"))
}
pub(crate) fn getaddrinfo(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    if args.len() < GETADDRINFO_ARITY {
        return Err(RootedError::host(
            "cares_wrap.getaddrinfo requires five arguments",
        ));
    }
    let hostname = c
        .string_text(args[1])?
        .ok_or_else(|| RootedError::host("invalid cares_wrap hostname"))?;
    // Same IDNA crate already used by URL host policy; invalid names reach native EAI_NONAME.
    let hostname = idna::domain_to_ascii(&hostname).unwrap_or(hostname);
    let family = match integer(c, args[FAMILY_ARG])? {
        0 => backend::Family::Any,
        FAMILY_V4 => backend::Family::V4,
        FAMILY_V6 => backend::Family::V6,
        _ => return Err(RootedError::host("invalid cares_wrap family")),
    };
    let hints = integer(c, args[HINTS_ARG])?;
    let order = match integer(c, args[ORDER_ARG])? {
        DNS_ORDER_IPV4_FIRST => backend::Order::V4First,
        DNS_ORDER_IPV6_FIRST => backend::Order::V6First,
        _ => backend::Order::Verbatim,
    };
    submit(c, args[0], "GETADDRINFOREQWRAP", move || {
        Completion::Addresses(backend::resolve(&hostname, family, hints, order))
    })
}
pub(crate) fn getnameinfo(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    if args.len() < GETNAMEINFO_ARITY {
        return Err(RootedError::host(
            "cares_wrap.getnameinfo requires three arguments",
        ));
    }
    let address = c
        .string_text(args[1])?
        .and_then(|text| text.parse::<std::net::IpAddr>().ok())
        .ok_or_else(|| RootedError::host("cares_wrap.getnameinfo requires a numeric IP address"))?;
    let port = c
        .rooted_value(args[PORT_ARG])
        .and_then(Value::as_number)
        .filter(|number| {
            number.is_finite()
                && number.fract() == 0.0
                && *number >= 0.0
                && *number <= u32::MAX as f64
        })
        .ok_or_else(|| RootedError::host("cares_wrap.getnameinfo requires uint32 port"))?
        as u32 as u16;
    submit(c, args[0], "GETNAMEINFOREQWRAP", move || {
        Completion::Name(service_backend::lookup(address, port))
    })
}
fn submit(
    c: &mut Context<'_>,
    request_object: RootId,
    resource_type: &str,
    work: impl FnOnce() -> Completion + Send + 'static,
) -> Result<RootId, RootedError> {
    let state = node_state(c);
    let async_id = super::async_hooks_shared_vm::create_context(&state);
    if let Err(error) =
        super::async_hooks_shared_vm::emit_init(c, request_object, resource_type, async_id)
    {
        super::async_hooks_shared_vm::complete_callback_context(c, async_id)?;
        return Err(error);
    }
    let request = match c.retain(request_object) {
        Ok(request) => request,
        Err(error) => {
            super::async_hooks_shared_vm::complete_callback_context(c, async_id)?;
            return Err(error);
        }
    };
    let (reply, receiver) = mpsc::channel();
    let submitted = state.borrow_mut().native.tasks.submit(move || {
        let _ = reply.send(work());
    });
    if let Err(error) = submitted {
        return refused_submission(c, request, async_id, error);
    }
    state.borrow_mut().poll_on(
        crate::host::node_host::PollSlot::Cares,
        |runtime, program, _| poll(runtime, program),
    );
    state.borrow_mut().modules.dns.pending.push(Pending {
        request,
        async_id,
        receiver,
    });
    Ok(c.number(0.0))
}

/// Undoes a request whose work the native pool refused: its root is released and its async
/// context completes. An OS error becomes the negated errno the binding returns to JavaScript.
fn refused_submission(
    c: &mut Context<'_>,
    request: RootId,
    async_id: u64,
    error: std::io::Error,
) -> Result<RootId, RootedError> {
    c.release_root(request);
    super::async_hooks_shared_vm::complete_callback_context(c, async_id)?;
    match error.raw_os_error() {
        Some(errno) => Ok(c.number((-errno) as f64)),
        None => Err(RootedError::host(format!(
            "native DNS work submission failed: {error}"
        ))),
    }
}
/// Removes the first pending request whose worker has produced its result. A worker that
/// disconnected before completing releases its request's roots and async context, then fails.
fn take_completed(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    shared: &RefCell<SharedNodeState>,
) -> Result<Option<(Pending, Completion)>, String> {
    let mut state = shared.borrow_mut();
    for index in 0..state.modules.dns.pending.len() {
        match state.modules.dns.pending[index].receiver.try_recv() {
            Ok(result) => return Ok(Some((state.modules.dns.pending.remove(index), result))),
            Err(mpsc::TryRecvError::Empty) => {}
            Err(mpsc::TryRecvError::Disconnected) => {
                let pending = state.modules.dns.pending.remove(index);
                drop(state);
                super::async_hooks_shared_vm::complete_runtime_context(runtime, pending.async_id);
                runtime.release_root(pending.request);
                return Err("native DNS worker disconnected before completion".to_owned());
            }
        }
    }
    Ok(None)
}

/// The callback of a finished request (its `oncomplete` property) and the arguments it receives.
/// A failed factory call releases the callback and fails the request.
fn prepare_callback(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    shared: &RefCell<SharedNodeState>,
    pending: &Pending,
    outcome: Completion,
    temporaries: &mut Vec<RootId>,
) -> Result<(RootId, Vec<RootId>), RootedError> {
    let key = runtime.string_rooted("oncomplete");
    temporaries.push(key);
    let callback = runtime.get_property_rooted(pending.request, key)?;
    match completion_args(runtime, shared, outcome, temporaries) {
        Ok(args) => Ok((callback, args)),
        Err(error) => {
            runtime.release_root(callback);
            Err(error)
        }
    }
}

/// The arguments a finished request passes its callback: a status with its result, or the error
/// status alone.
fn completion_args(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    shared: &RefCell<SharedNodeState>,
    outcome: Completion,
    temporaries: &mut Vec<RootId>,
) -> Result<Vec<RootId>, RootedError> {
    Ok(match outcome {
        Completion::Addresses(Ok(addresses)) => {
            address_args(runtime, shared, addresses, temporaries)?
        }
        Completion::Name(Ok(info)) => vec![
            runtime.root(Value::number(0.0)),
            runtime.string_rooted(&info.hostname),
            runtime.string_rooted(&info.service),
        ],
        Completion::Addresses(Err(error)) => vec![
            runtime.root(Value::number(uv_error::status(error) as f64)),
            runtime.root(Value::NULL),
        ],
        Completion::Name(Err(error)) => vec![
            runtime.root(Value::number(uv_error::status(error) as f64)),
            runtime.root(Value::NULL),
            runtime.root(Value::NULL),
        ],
    })
}

/// The arguments of a successful `getaddrinfo`: the addresses, wrapped by the array factory.
fn address_args(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    shared: &RefCell<SharedNodeState>,
    addresses: Vec<std::net::IpAddr>,
    temporaries: &mut Vec<RootId>,
) -> Result<Vec<RootId>, RootedError> {
    let mut roots = Vec::new();
    for address in addresses {
        let root = runtime.string_rooted(&address.to_string());
        temporaries.push(root);
        roots.push(root);
    }
    let factory = shared
        .borrow()
        .modules
        .dns
        .array_factory
        .expect("DNS array factory initialized");
    let undefined = runtime.root(Value::UNDEFINED);
    temporaries.push(undefined);
    let values = runtime.call_rooted(factory, undefined, &roots)?;
    Ok(vec![runtime.root(Value::number(0.0)), values])
}

/// Hands a prepared completion to the canonical native callback dispatcher.
fn deliver(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
    pending: Pending,
    callback: RootId,
    args: Vec<RootId>,
    temporaries: Vec<RootId>,
) -> Result<(), String> {
    // Retain a separate resource root because receiver and execution own roots independently.
    let resource = runtime.root(
        runtime
            .rooted_value(pending.request)
            .expect("retained DNS request"),
    );
    let callback = super::shared_event_loop::SharedCallback {
        execution: Some(super::shared_event_loop::CallbackExecution {
            lifetime: crate::modules::shared_event_loop::CallbackLifetime::Operation,
            optional_callback: None,
            id: pending.async_id,
            resource,
        }),
        callback,
        receiver: pending.request,
        args,
    };
    for root in temporaries {
        runtime.release_root(root);
    }
    super::process_shared_vm::invoke_async_callback(runtime, program, callback)?;
    Ok(())
}

/// Routes a request whose callback could not be prepared: its temporaries and roots are released,
/// its async context completes, and the error goes to the callback failure route.
fn fail(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
    pending: Pending,
    temporaries: Vec<RootId>,
    error: RootedError,
) -> Result<(), String> {
    for root in temporaries {
        runtime.release_root(root);
    }
    super::async_hooks_shared_vm::complete_runtime_context(runtime, pending.async_id);
    runtime.release_root(pending.request);
    super::process_shared_vm::route_callback_failure(runtime, program, error)?;
    Ok(())
}

/// Poll phase transfers retained roots to the canonical native callback dispatcher.
pub(crate) fn poll(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
) -> Result<bool, String> {
    let shared = runtime.host_mut().shared_state();
    let Some((pending, outcome)) = take_completed(runtime, &shared)? else {
        return Ok(false);
    };
    let mut temporaries = Vec::new();
    match prepare_callback(runtime, &shared, &pending, outcome, &mut temporaries) {
        Ok((callback, args)) => deliver(runtime, program, pending, callback, args, temporaries)?,
        Err(error) => fail(runtime, program, pending, temporaries, error)?,
    }
    Ok(true)
}
pub(crate) fn cleanup(runtime: &mut quench_runtime::Runtime<NodeHost>) {
    let shared = runtime.host_mut().shared_state();
    let (pending, factory) = {
        let mut state = shared.borrow_mut();
        (
            std::mem::take(&mut state.modules.dns.pending),
            state.modules.dns.array_factory.take(),
        )
    };
    for pending in pending {
        super::async_hooks_shared_vm::complete_runtime_context(runtime, pending.async_id);
        runtime.release_root(pending.request);
    }
    if let Some(factory) = factory {
        runtime.release_root(factory);
    }
}

impl State {
    pub(crate) fn write_snapshot(
        &self,
        writer: &mut quench_runtime::snapshot::Writer<'_>,
    ) -> quench_runtime::snapshot::SnapshotResult<()> {
        use quench_runtime::snapshot::Snap;
        use crate::host::startup_snapshot::require_quiescent;
        let Self {
            array_factory,
            pending,
        } = self;
        require_quiescent(pending.is_empty(), "a DNS query")?;
        array_factory.snap(writer)
    }
    pub(crate) fn read_snapshot(
        &mut self,
        reader: &mut quench_runtime::snapshot::Reader<'_>,
    ) -> quench_runtime::snapshot::SnapshotResult<()> {
        self.array_factory = quench_runtime::snapshot::Snap::unsnap(reader)?;
        Ok(())
    }
}
