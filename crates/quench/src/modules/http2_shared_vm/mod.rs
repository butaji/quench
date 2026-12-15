//! Node's `http2` (lib/http2.js and lib/internal/http2/*) over a Rust HTTP/2 engine:
//! `connection` holds each connection's protocol state (framing, HPACK, flow control,
//! settings, pings, GOAWAY) and the sessions, streams, servers and compatibility classes
//! project it as Node's JavaScript API over any `net` or `tls` socket.

#[path = "argument_types.rs"]
mod argument_types;
pub(crate) mod compat;
mod connection;
mod constants;
mod faults;
mod frame;
mod headers;
mod hpack;
mod huffman;
#[path = "intrinsics.rs"]
mod intrinsics;
#[path = "js_objects.rs"]
mod js_objects;
mod server;
mod session;
mod settings;
pub(crate) mod stream;

pub(crate) use compat::member as compat_member;
pub(crate) use server::member as server_member;
pub(crate) use session::member as session_member;
pub(crate) use stream::member as stream_member;

use crate::modules::host_members::define_data;
use crate::modules::event_target_shared_vm::{Attrs, Attr, Key};
use crate::modules::buffer_codec;
use crate::modules::host_members::{current, function, members};
use crate::modules::js::{
    THIRD_ARGUMENT, call_method, get, is_undefined, node_state, put, Context, Outcome,
};
use crate::modules::util_shared_vm::{validate_boolean, validate_function, validate_number};
use argument_types::{assert_is_object, types_expectation};
use connection::Connection;
use faults::Fault;
use intrinsics::{Class, Intrinsics, Slot};
use js_objects::{
    assign, bound, cached_socket_proxy, class_methods, closure, inspect_as, install_inspect,
    proxy_handler, spread,
};
use quench_runtime::{RootId, RootedError};
use rustc_hash::FxHashMap;
use std::collections::VecDeque;

/// Node's default SETTINGS_MAX_HEADER_LIST_SIZE (`getDefaultSettings().maxHeaderListSize`).
const DEFAULT_MAX_HEADER_LIST_SIZE: u32 = 65_535;
/// `2 ** 32 - 1`, the bound of Node's 32-bit setting and code validation.
const MAX_INT: f64 = u32::MAX as f64;

/// A live session's host side, from construction until it is cleaned up: its protocol
/// connection once the socket is ready, and the streams it multiplexes.
struct SessionHandle {
    object: RootId,
    socket: RootId,
    connection: Option<Connection>,
    /// Streams with an id, and pending streams (client requests before their id).
    streams: FxHashMap<u32, u64>,
    pending: Vec<u64>,
    /// Callbacks of SETTINGS and PING frames awaiting acknowledgement, in order.
    settings_callbacks: VecDeque<RootId>,
    ping_callbacks: VecDeque<RootId>,
    /// Whether `session::drive` is delivering this session's events.
    driving: Driving,
    /// Whether an immediate will send the connection's queued frames.
    write: Schedule,
    /// Events taken from the connection and not yet delivered, and whether a tick will
    /// deliver the next of them.
    deferred: VecDeque<connection::Event>,
    continuation: Schedule,
}

/// Whether `session::drive` is delivering a session's events.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Driving {
    #[default]
    Idle,
    Delivering,
}

impl Driving {
    /// Starts delivery; false when it is already under way.
    fn start(&mut self) -> bool {
        match self {
            Self::Idle => {
                *self = Self::Delivering;
                true
            }
            Self::Delivering => false,
        }
    }

    fn finish(&mut self) {
        *self = Self::Idle;
    }
}

/// Whether a tick or immediate is queued to continue a session's work.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Schedule {
    #[default]
    Unscheduled,
    Scheduled,
}

impl Schedule {
    /// Queues the work; false when it was already queued.
    fn schedule(&mut self) -> bool {
        match self {
            Self::Unscheduled => {
                *self = Self::Scheduled;
                true
            }
            Self::Scheduled => false,
        }
    }

    fn is_scheduled(self) -> bool {
        matches!(self, Self::Scheduled)
    }

    fn clear(&mut self) {
        *self = Self::Unscheduled;
    }
}

/// A live stream's host side, from construction until it is destroyed.
struct StreamHandle {
    object: RootId,
    session: u64,
    id: Option<u32>,
    /// The write callbacks awaiting their chunks' framing, each with its chunk count.
    writes: VecDeque<(RootId, usize)>,
    /// A request head waiting for the session to connect.
    request: Option<session::PendingRequest>,
}

#[derive(Default)]
pub(crate) struct State {
    next_handle: u64,
    sessions: FxHashMap<u64, SessionHandle>,
    streams: FxHashMap<u64, StreamHandle>,
    intrinsics: Option<Intrinsics>,
    /// The compatibility API's one-time warnings, given once per process.
    status_message_warned: bool,
    connection_header_warned: bool,
}

impl State {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    fn allocate(&mut self) -> u64 {
        self.next_handle += 1;
        self.next_handle
    }

    pub(crate) fn write_snapshot(
        &self,
        writer: &mut quench_runtime::snapshot::Writer<'_>,
    ) -> quench_runtime::snapshot::SnapshotResult<()> {
        use quench_runtime::snapshot::Snap;
        use crate::host::startup_snapshot::require_quiescent;
        let Self {
            next_handle,
            sessions,
            streams,
            intrinsics,
            status_message_warned,
            connection_header_warned,
        } = self;
        require_quiescent(
            sessions.is_empty() && streams.is_empty(),
            "an HTTP/2 session",
        )?;
        next_handle.snap(writer)?;
        intrinsics.snap(writer)?;
        status_message_warned.snap(writer)?;
        connection_header_warned.snap(writer)
    }

    pub(crate) fn read_snapshot(
        &mut self,
        reader: &mut quench_runtime::snapshot::Reader<'_>,
    ) -> quench_runtime::snapshot::SnapshotResult<()> {
        self.next_handle = quench_runtime::snapshot::Snap::unsnap(reader)?;
        self.sessions.clear();
        self.streams.clear();
        self.intrinsics = quench_runtime::snapshot::Snap::unsnap(reader)?;
        self.status_message_warned = quench_runtime::snapshot::Snap::unsnap(reader)?;
        self.connection_header_warned = quench_runtime::snapshot::Snap::unsnap(reader)?;
        Ok(())
    }
}

/// Run `f` over the module's host state.
fn with_state<T>(c: &mut Context<'_>, f: impl FnOnce(&mut State) -> T) -> T {
    let shared = node_state(c);
    let mut shared = shared.borrow_mut();
    f(&mut shared.http2)
}

fn intrinsics(c: &mut Context<'_>) -> Result<Intrinsics, RootedError> {
    with_state(c, |state| state.intrinsics)
        .ok_or_else(|| RootedError::host("http2 module is not initialized"))
}

fn class(c: &mut Context<'_>, class: Class) -> Outcome {
    Ok(intrinsics(c)?.classes[class as usize])
}

impl crate::modules::js::SlotKey for Slot {
    #[inline]
    fn key(self, c: &mut Context<'_>) -> Outcome {
        Ok(intrinsics(c)?.slots[self as usize])
    }
}

use crate::modules::js::get_slot;

fn put_slot(
    c: &mut Context<'_>,
    object: RootId,
    which: Slot,
    value: RootId,
) -> Result<(), RootedError> {
    let key = intrinsics(c)?.slots[which as usize];
    define_data(c, object, &[(Key::Rooted(key), value)], Attrs::HIDDEN)
}

fn put_slot_number(
    c: &mut Context<'_>,
    object: RootId,
    which: Slot,
    value: f64,
) -> Result<(), RootedError> {
    let value = c.number(value);
    put_slot(c, object, which, value)
}

fn put_slot_bool(
    c: &mut Context<'_>,
    object: RootId,
    which: Slot,
    value: bool,
) -> Result<(), RootedError> {
    let value = c.boolean(value);
    put_slot(c, object, which, value)
}

fn slot_number(c: &mut Context<'_>, object: RootId, which: Slot) -> Result<f64, RootedError> {
    let value = get_slot(c, object, which)?;
    Ok(c.rooted_value(value)
        .and_then(|value| value.as_number())
        .unwrap_or(0.0))
}

fn slot_truthy(c: &mut Context<'_>, object: RootId, which: Slot) -> Result<bool, RootedError> {
    let value = get_slot(c, object, which)?;
    c.truthy_rooted(value)
}

/// Whether bit `flag` of the object's `kState.flags` is set.
fn has_flag(c: &mut Context<'_>, object: RootId, flag: u32) -> Result<bool, RootedError> {
    Ok(slot_number(c, object, Slot::Flags)? as u32 & flag != 0)
}

fn set_flag(c: &mut Context<'_>, object: RootId, flag: u32, on: bool) -> Result<(), RootedError> {
    let flags = slot_number(c, object, Slot::Flags)? as u32;
    let flags = if on { flags | flag } else { flags & !flag };
    put_slot_number(c, object, Slot::Flags, f64::from(flags))
}

/// Whether `session` enforces single-value fields: unless its options turned that off.
fn strict_single_values(c: &mut Context<'_>, session: RootId) -> Result<bool, RootedError> {
    if !c.is_object_rooted(session)? {
        return Ok(true);
    }
    let strict = get_slot(c, session, Slot::StrictSingleValueFields)?;
    Ok(c.rooted_value(strict).and_then(|value| value.as_bool()) != Some(false))
}

/// The host handle id an object's `kHandle` slot names, while it is live.
fn handle_of(c: &mut Context<'_>, object: RootId) -> Result<Option<u64>, RootedError> {
    let value = get_slot(c, object, Slot::Handle)?;
    Ok(c.rooted_value(value)
        .and_then(|value| value.as_number())
        .map(|id| id as u64))
}

/// `process.nextTick(emit, target, event, ...args)`.
fn emit_next_tick(
    c: &mut Context<'_>,
    target: RootId,
    event: &str,
    args: &[RootId],
) -> Result<(), RootedError> {
    let emit = class(c, Class::Emit)?;
    let event = c.string_rooted(event);
    let mut values = vec![target, event];
    values.extend_from_slice(args);
    crate::modules::stream_shared_vm::next_tick(c, emit, &values)
}

/// `setImmediate(callback, ...args)`.
fn set_immediate(
    c: &mut Context<'_>,
    callback: RootId,
    args: &[RootId],
) -> Result<(), RootedError> {
    let mut values = vec![callback];
    values.extend_from_slice(args);
    let undefined = c.undefined();
    crate::modules::timers_shared_vm::set_immediate(c, undefined, &values).map(drop)
}

use crate::modules::util_shared_vm::validate_integer_in as validate_integer;

/// The octets of a Latin-1 string (Node's header and ALTSVC encoding).
fn latin1(c: &mut Context<'_>, value: RootId) -> Result<Vec<u8>, RootedError> {
    Ok(buffer_codec::encode_units(
        &c.to_string_code_units(value)?,
        "latin1",
    ))
}

fn latin1_string(c: &mut Context<'_>, bytes: &[u8]) -> RootId {
    c.string_units_rooted(&buffer_codec::decode_units(bytes, "latin1"))
}

fn buffer(c: &mut Context<'_>, bytes: Vec<u8>) -> Outcome {
    crate::modules::buffer_shared_vm::from_vec(c, bytes)
}

pub(crate) fn module(c: &mut Context<'_>) -> Outcome {
    crate::host::shared_vm::commonjs::http2_module(c)
}

members!(
    Module,
    "http2Module",
    [
        Connect,
        CreateServer,
        CreateSecureServer,
        GetDefaultSettings,
        GetPackedSettings,
        GetUnpackedSettings,
        PerformServerHandshake,
        /// `emit(self, ...args)`.
        Emit,
    ]
);

/// The `http2` exports that are functions, and the member each one is (`None` for
/// `constants`, the constants object).
const MODULE_EXPORTS: [(&str, Option<Module>); 8] = [
    ("connect", Some(Module::Connect)),
    ("constants", None),
    ("createServer", Some(Module::CreateServer)),
    ("createSecureServer", Some(Module::CreateSecureServer)),
    ("getDefaultSettings", Some(Module::GetDefaultSettings)),
    ("getPackedSettings", Some(Module::GetPackedSettings)),
    ("getUnpackedSettings", Some(Module::GetUnpackedSettings)),
    (
        "performServerHandshake",
        Some(Module::PerformServerHandshake),
    ),
];

/// Allocates the private symbols and class roots the module keeps, retained until the
/// module is released.
fn init_intrinsics(c: &mut Context<'_>) -> Result<(), RootedError> {
    let undefined = c.undefined();
    let mut slots = [undefined; Slot::ALL.len()];
    for slot in &mut slots {
        let symbol = c.private_symbol_rooted(None);
        *slot = c.retain(symbol)?;
    }
    let mut classes = [undefined; Class::COUNT];
    for class in &mut classes {
        *class = c.retain(undefined)?;
    }
    with_state(c, |state| {
        state.intrinsics = Some(Intrinsics { slots, classes })
    });
    Ok(())
}

/// Builds the `http2` builtin the module cache keeps.
pub(crate) fn build_module(c: &mut Context<'_>) -> Outcome {
    init_intrinsics(c)?;
    let sensitive = c.symbol_rooted(Some("sensitiveHeaders"));
    set_class(c, Class::SensitiveHeaders, sensitive)?;
    let emit = function(c, Module::Emit, "emit", &[])?;
    set_class(c, Class::Emit, emit)?;
    crate::modules::stream_shared_vm::module(c)?;
    session::build(c)?;
    stream::build(c)?;
    let (request, response) = compat::build(c)?;
    server::build(c)?;

    let module = c.object_rooted()?;
    let constants = constants_object(c)?;
    for (name, member) in MODULE_EXPORTS {
        let value = match member {
            Some(member) => function(c, member, name, &[])?,
            None => constants,
        };
        put(c, module, name, value)?;
    }
    put(c, module, "sensitiveHeaders", sensitive)?;
    put(c, module, "Http2ServerRequest", request)?;
    put(c, module, "Http2ServerResponse", response)?;
    Ok(module)
}

/// `internalBinding('http2')`: the constants and `nameForErrorCode`.
pub(crate) fn binding(c: &mut Context<'_>) -> Outcome {
    let module = module(c)?;
    let binding = c.object_rooted()?;
    let constants = get(c, module, "constants")?;
    put(c, binding, "constants", constants)?;
    let names = c.object_rooted()?;
    for code in frame::ErrorCode::ALL {
        let name = c.string_rooted(code.name());
        put(c, names, &(code as u32).to_string(), name)?;
    }
    put(c, binding, "nameForErrorCode", names)?;
    Ok(binding)
}

/// Replace a class root.
fn set_class(c: &mut Context<'_>, which: Class, value: RootId) -> Result<(), RootedError> {
    let retained = c.retain(value)?;
    let previous = with_state(c, |state| {
        let intrinsics = state.intrinsics.as_mut()?;
        Some(std::mem::replace(
            &mut intrinsics.classes[which as usize],
            retained,
        ))
    });
    if let Some(previous) = previous {
        c.release_root(previous);
    }
    Ok(())
}

/// `http2.constants`: a plain object of read-only, enumerable values.
fn constants_object(c: &mut Context<'_>) -> Outcome {
    let object = c.object_rooted()?;
    for (name, constant) in constants::CONSTANTS {
        let value = match constant {
            constants::Constant::Number(number) => c.number(number),
            constants::Constant::Text(text) => c.string_rooted(text),
        };
        let key = c.string_rooted(name);
        define_data(c, object, &[(Key::Rooted(key), value)], Attrs::of(&[Attr::Enumerable]))?;
    }
    Ok(object)
}

pub(crate) fn module_member(c: &mut Context<'_>, _this: RootId, args: &[RootId]) -> Outcome {
    let undefined = c.undefined();
    let at = |index: usize| args.get(index).copied().unwrap_or(undefined);
    match current::<Module>(c)? {
        Module::Connect => session::connect(c, at(0), at(1), at(THIRD_ARGUMENT)),
        Module::CreateServer => {
            let (mut options, mut handler) = (at(0), at(1));
            if c.is_callable_rooted(options)? {
                handler = options;
                options = c.object_rooted()?;
            }
            let class = class(c, Class::Http2Server)?;
            c.construct_rooted(class, class, &[options, handler])
        }
        Module::CreateSecureServer => {
            let class = class(c, Class::Http2SecureServer)?;
            c.construct_rooted(class, class, &[at(0), at(1)])
        }
        Module::GetDefaultSettings => settings::default_settings(c),
        Module::GetPackedSettings => settings::packed(c, at(0)),
        Module::GetUnpackedSettings => settings::unpacked(c, at(0), at(1)),
        Module::PerformServerHandshake => {
            let options = server::initialize_options(c, at(1))?;
            let class = class(c, Class::ServerHttp2Session)?;
            c.construct_rooted(class, class, &[options, at(0), undefined])
        }
        Module::Emit => {
            let Some((&target, rest)) = args.split_first() else {
                return Ok(undefined);
            };
            call_method(c, target, "emit", rest)?;
            Ok(undefined)
        }
    }
}

/// `new URL(text)`.
fn url(c: &mut Context<'_>, text: RootId) -> Outcome {
    let global = c.global_root()?;
    // A lazy global read by name: its initializer is linked with this read.
    let _ = crate::host::shared_vm::operation!("utilLazyPropertyInitialize");
    let class = get(c, global, "URL")?;
    c.construct_rooted(class, class, &[text])
}

use quench_runtime::units::FIXED_EXPONENTIAL_FROM;

/// Fault values whose message shows a number as JavaScript prints it.
fn number_text(value: f64) -> String {
    if value.fract() == 0.0 && value.abs() < FIXED_EXPONENTIAL_FROM {
        format!("{}", value as i64)
    } else {
        format!("{value}")
    }
}

fn throw(c: &mut Context<'_>, fault: Fault, values: &[&str]) -> RootedError {
    fault.throw(c, values)
}

/// `process.emitWarning(message[, kind])`.
fn emit_warning(c: &mut Context<'_>, message: &str, kind: Option<&str>) -> Result<(), RootedError> {
    let global = c.global_root()?;
    let process = get(c, global, "process")?;
    let mut values = vec![c.string_rooted(message)];
    if let Some(kind) = kind {
        values.push(c.string_rooted(kind));
    }
    call_method(c, process, "emitWarning", &values).map(drop)
}
