//! `internalBinding('serdes')` (src/node_serdes.cc): the `Serializer` and `Deserializer`
//! classes over the runtime's V8 value serializer. Their delegates are the objects' own
//! `_writeHostObject`, `_getSharedArrayBufferId`, `_getDataCloneError` and
//! `_readHostObject` methods, as Node's `SerializerContext` looks them up per call. Each
//! object keeps its handle id in a private slot; a collected object's handle is released
//! after the collection.

use crate::modules::event_target_shared_vm::{Attrs, DataValue, Key, Member, install_members};
use crate::host::NodeHost;
use crate::host::shared_vm::{MarkedOperation, marked_operation};
use crate::modules::js::{Context, arg, functions, node_state};
use crate::modules::node_errors_shared_vm::{ErrorClass, throw_coded};
use quench_runtime::{BuiltinBrand, DeserializerDelegate, HostObjectRead, HostWeakRoot, RootId, RootedError, SerializerDelegate, SharedWireInput, Value, ValueDeserializer, ValueSerializer, WireInput, WireOutput};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

#[path = "serdes_shared_vm/ops.rs"]
mod ops;
#[path = "serdes_shared_vm/views.rs"]
mod views;

pub(crate) use ops::{
    read_double, read_header, read_raw_bytes, read_uint32, read_uint64, read_value,
    receive_array_buffer, release_buffer, transfer_array_buffer, treat_views_as_host_objects,
    wire_format_version, write_double, write_header, write_raw_bytes, write_uint32, write_uint64,
    write_value,
};
pub(crate) use views::{read_view, view_bytes, write_view};

/// One serializer: the runtime state, absent while a `writeValue` runs, and its output.
struct SerializerEntry {
    identity: HostWeakRoot,
    serializer: Option<ValueSerializer>,
    output: WireOutput,
}

struct DeserializerEntry {
    identity: HostWeakRoot,
    deserializer: Option<ValueDeserializer>,
    input: SharedWireInput,
}

/// This VM's live scripted serializers and deserializers by handle id.
#[derive(Default)]
pub(crate) struct State {
    next_id: u64,
    serializers: HashMap<u64, SerializerEntry>,
    deserializers: HashMap<u64, DeserializerEntry>,
}

impl State {
    fn allocate(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id
    }

    /// Forget runtime roots when the VM heap is replaced.
    pub(crate) fn reset(&mut self) {
        *self = Self::default();
    }
}

fn state(c: &mut Context<'_>) -> Rc<RefCell<crate::host::SharedNodeState>> {
    node_state(c)
}

fn handle(c: &mut Context<'_>, receiver: RootId) -> Result<u64, RootedError> {
    let key = handle_key(c)?;
    let value = if c.is_object_rooted(receiver)? {
        c.get_property_rooted(receiver, key)?
    } else {
        c.undefined()
    };
    match c.rooted_value(value).and_then(Value::as_number) {
        Some(id) => Ok(id as u64),
        None => {
            let error = c.type_error_rooted("Illegal invocation")?;
            Err(c.throw(error))
        }
    }
}

/// ECMAScript ToUint32.
fn uint32(c: &mut Context<'_>, value: RootId) -> Result<u32, RootedError> {
    Ok(quench_runtime::units::to_uint32(c.to_number(value)?))
}

pub(crate) fn serializer_output(
    c: &mut Context<'_>,
    receiver: RootId,
) -> Result<WireOutput, RootedError> {
    let id = handle(c, receiver)?;
    let shared = state(c);
    let shared = shared.borrow();
    shared
        .modules
        .serdes
        .serializers
        .get(&id)
        .map(|entry| entry.output.clone())
        .ok_or_else(|| RootedError::host("released serializer"))
}

pub(crate) fn deserializer_input(
    c: &mut Context<'_>,
    receiver: RootId,
) -> Result<SharedWireInput, RootedError> {
    let id = handle(c, receiver)?;
    let shared = state(c);
    let shared = shared.borrow();
    shared
        .modules
        .serdes
        .deserializers
        .get(&id)
        .map(|entry| entry.input.clone())
        .ok_or_else(|| RootedError::host("released deserializer"))
}

pub(crate) fn throw_error(c: &mut Context<'_>, message: &str) -> RootedError {
    match c.error_rooted(message) {
        Ok(error) => c.throw(error),
        Err(error) => error,
    }
}

fn method(
    c: &mut Context<'_>,
    receiver: RootId,
    name: &str,
) -> Result<Option<RootId>, RootedError> {
    let key = c.string_rooted(name);
    let value = c.get_property_rooted(receiver, key)?;
    Ok(c.is_callable_rooted(value)?.then_some(value))
}

pub(crate) use quench_runtime::DESERIALIZATION_ERROR;

/// The prototype methods of `Serializer` and `Deserializer`, in Node's order: `(name,
/// operation)`.
const SERIALIZER_METHODS: [(&str, MarkedOperation); 9] = [
    ("writeHeader", marked_operation!("serdesWriteHeader")),
    ("writeValue", marked_operation!("serdesWriteValue")),
    ("releaseBuffer", marked_operation!("serdesReleaseBuffer")),
    (
        "transferArrayBuffer",
        marked_operation!("serdesTransferArrayBuffer"),
    ),
    ("writeUint32", marked_operation!("serdesWriteUint32")),
    ("writeUint64", marked_operation!("serdesWriteUint64")),
    ("writeDouble", marked_operation!("serdesWriteDouble")),
    ("writeRawBytes", marked_operation!("serdesWriteRawBytes")),
    (
        "_setTreatArrayBufferViewsAsHostObjects",
        marked_operation!("serdesTreatViewsAsHostObjects"),
    ),
];
const DESERIALIZER_METHODS: [(&str, MarkedOperation); 8] = [
    ("readHeader", marked_operation!("serdesReadHeader")),
    ("readValue", marked_operation!("serdesReadValue")),
    (
        "getWireFormatVersion",
        marked_operation!("serdesWireFormatVersion"),
    ),
    (
        "transferArrayBuffer",
        marked_operation!("serdesReceiveArrayBuffer"),
    ),
    ("readUint32", marked_operation!("serdesReadUint32")),
    ("readUint64", marked_operation!("serdesReadUint64")),
    ("readDouble", marked_operation!("serdesReadDouble")),
    ("_readRawBytes", marked_operation!("serdesReadRawBytes")),
];

/// A class whose prototype holds `methods` and then, as V8's templates order it,
/// `constructor`.
fn class(
    c: &mut Context<'_>,
    name: &str,
    constructor: quench_runtime::HostFunctionId,
    methods: &[(&str, MarkedOperation)],
) -> Result<RootId, RootedError> {
    let class = c.host_constructor_named(constructor, name)?;
    let key = c.string_rooted("prototype");
    let prototype = c.get_property_rooted(class, key)?;
    let key = c.string_rooted("constructor");
    c.delete_property_rooted(prototype, key)?;
    functions(c, prototype, methods)?;
    let key = c.string_rooted("constructor");
    install_members(
        c,
        prototype,
        &[Member::Data(Key::Rooted(key), DataValue::Capture(0))],
        Attrs::HIDDEN,
        &[class],
    )?;
    Ok(class)
}

/// `internalBinding('serdes')`: `{ Serializer, Deserializer }`.
pub(crate) fn binding(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    crate::host::shared_vm::commonjs::cached_native_binding(c, "\0binding:serdes", |c| {
        let binding = c.object_rooted()?;
        let serializer = class(
            c,
            "Serializer",
            crate::host::shared_vm::operation!("serdesSerializer"),
            &SERIALIZER_METHODS,
        )?;
        c.assign_named_property_rooted(binding, "Serializer", serializer)?;
        let deserializer = class(
            c,
            "Deserializer",
            crate::host::shared_vm::operation!("serdesDeserializer"),
            &DESERIALIZER_METHODS,
        )?;
        c.assign_named_property_rooted(binding, "Deserializer", deserializer)?;
        Ok(binding)
    })
}

/// The private symbol a serializer or deserializer keeps its handle id under.
fn handle_key(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    crate::host::shared_vm::commonjs::cached_native_binding(c, "\0binding:serdes-handle", |c| {
        Ok(c.private_symbol_rooted(Some("serdes handle")))
    })
}

fn construct_call_required(c: &mut Context<'_>, name: &str) -> Result<(), RootedError> {
    if c.new_target_rooted().is_some() {
        return Ok(());
    }
    let error = c.type_error_rooted(&format!(
        "Class constructor {name} cannot be invoked without 'new'"
    ))?;
    super::node_errors_shared_vm::decorate_type_error(
        c,
        error,
        crate::modules::codes::CONSTRUCT_CALL_REQUIRED,
    )?;
    Err(c.throw(error))
}

fn bind_handle(c: &mut Context<'_>, receiver: RootId) -> Result<(u64, HostWeakRoot), RootedError> {
    let id = state(c).borrow_mut().modules.serdes.allocate();
    let key = handle_key(c)?;
    let value = c.number(id as f64);
    install_members(
        c,
        receiver,
        &[Member::Data(Key::Rooted(key), DataValue::Capture(0))],
        Attrs::of(&[]),
        &[value],
    )?;
    Ok((id, c.host_weak_root(receiver)?))
}

/// `new Serializer()`.
pub(crate) fn serializer(
    c: &mut Context<'_>,
    receiver: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    construct_call_required(c, "Serializer")?;
    let (id, identity) = bind_handle(c, receiver)?;
    let output = WireOutput::default();
    let serializer = ValueSerializer::new(output.clone());
    state(c).borrow_mut().modules.serdes.serializers.insert(
        id,
        SerializerEntry {
            identity,
            serializer: Some(serializer),
            output,
        },
    );
    Ok(receiver)
}

/// `new Deserializer(buffer)`: reads `buffer`, which it keeps as its `buffer` property.
pub(crate) fn deserializer(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    construct_call_required(c, "Deserializer")?;
    let view = arg(c, args, 0);
    let Some(bytes) = view_bytes(c, view)? else {
        return Err(throw_coded(
            c,
            ErrorClass::TypeError,
            crate::modules::codes::INVALID_ARG_TYPE,
            "buffer must be a TypedArray or a DataView",
        ));
    };
    c.assign_named_property_rooted(receiver, "buffer", view)?;
    let (id, identity) = bind_handle(c, receiver)?;
    let input: SharedWireInput = Rc::new(RefCell::new(WireInput::new(bytes)));
    let deserializer = ValueDeserializer::new(input.clone());
    state(c).borrow_mut().modules.serdes.deserializers.insert(
        id,
        DeserializerEntry {
            identity,
            deserializer: Some(deserializer),
            input,
        },
    );
    Ok(receiver)
}

/// Release what the handles of collected serializers and deserializers root.
pub(crate) fn prune_collected(
    c: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let shared = state(c);
    let (serializers, deserializers) = dead_handles(c, &shared.borrow());
    for id in serializers {
        release_serializer(c, &shared, id);
    }
    for id in deserializers {
        release_deserializer(c, &shared, id);
    }
    Ok(c.undefined())
}

/// The handle ids of the serializers and deserializers whose objects were collected.
fn dead_handles(c: &Context<'_>, table: &crate::host::SharedNodeState) -> (Vec<u64>, Vec<u64>) {
    let dead = |identity: HostWeakRoot| !c.host_weak_root_is_live(identity);
    let serializers = table
        .modules
        .serdes
        .serializers
        .iter()
        .filter(|(_, entry)| dead(entry.identity))
        .map(|(id, _)| *id)
        .collect();
    let deserializers = table
        .modules
        .serdes
        .deserializers
        .iter()
        .filter(|(_, entry)| dead(entry.identity))
        .map(|(id, _)| *id)
        .collect();
    (serializers, deserializers)
}

fn release_serializer(
    c: &mut Context<'_>,
    shared: &Rc<RefCell<crate::host::SharedNodeState>>,
    id: u64,
) {
    let entry = shared.borrow_mut().modules.serdes.serializers.remove(&id);
    if let Some(mut entry) = entry {
        c.release_host_weak_root(entry.identity);
        if let Some(serializer) = entry.serializer.as_mut() {
            c.serializer_release(serializer);
        }
    }
}

fn release_deserializer(
    c: &mut Context<'_>,
    shared: &Rc<RefCell<crate::host::SharedNodeState>>,
    id: u64,
) {
    let entry = shared.borrow_mut().modules.serdes.deserializers.remove(&id);
    if let Some(mut entry) = entry {
        c.release_host_weak_root(entry.identity);
        if let Some(deserializer) = entry.deserializer.as_mut() {
            c.deserializer_release(deserializer);
        }
    }
}

/// After a collection: release what collected handles root, through `serdesPrune`.
pub(crate) fn prune(runtime: &mut quench_runtime::Runtime<NodeHost>) -> Result<(), RootedError> {
    let shared = runtime.host_mut().shared_state();
    if shared.borrow().modules.serdes.is_empty() {
        return Ok(());
    }
    let prune = runtime.host_function(crate::host::shared_vm::operation!("serdesPrune"))?;
    let result = runtime.call_rooted(prune, prune, &[]);
    runtime.release_root(prune);
    runtime.release_root(result?);
    Ok(())
}

impl State {
    fn is_empty(&self) -> bool {
        self.serializers.is_empty() && self.deserializers.is_empty()
    }

    pub(crate) fn write_snapshot(
        &self,
        writer: &mut quench_runtime::snapshot::Writer<'_>,
    ) -> quench_runtime::snapshot::SnapshotResult<()> {
        use quench_runtime::snapshot::Snap;
        use crate::host::startup_snapshot::require_quiescent;
        require_quiescent(self.is_empty(), "a v8 serializer")?;
        self.next_id.snap(writer)
    }
    pub(crate) fn read_snapshot(
        &mut self,
        reader: &mut quench_runtime::snapshot::Reader<'_>,
    ) -> quench_runtime::snapshot::SnapshotResult<()> {
        self.next_id = quench_runtime::snapshot::Snap::unsnap(reader)?;
        Ok(())
    }
}
