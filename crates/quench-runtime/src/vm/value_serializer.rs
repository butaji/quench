//! V8's value serialization (deps/v8/src/objects/value-serializer.cc, wire format 15).
//! One serializer serves `structuredClone`, `postMessage` and an embedder's scripted
//! `v8.Serializer`: a value becomes bytes, with objects numbered in first-reach order so
//! repeated and cyclic references resolve to one object, and embedder hooks writing host
//! objects and naming shared buffers. Guest code runs while serializing (getters,
//! coercions, hooks); deserializing only allocates, apart from host-object hooks.

use super::object_descriptors::PropertyDescriptorRecord;
use super::*;
use crate::shared_backing::SharedBacking;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

mod decode_containers;
mod decode_values;
mod encode_containers;
mod encode_scalars;
mod structured_clone;
mod transferables;

/// The format version this serializer writes (`kLatestVersion`).
pub const WIRE_FORMAT_VERSION: u32 = 15;
/// The oldest format the embedder API reads (`kMinimumNonLegacyVersion` in api.cc; V8's
/// legacy reader stays disabled), and the first version with view flags.
const MINIMUM_NON_LEGACY_VERSION: u32 = 13;
const VERSION_VIEW_FLAGS: u32 = 14;

/// `SerializationTag`.
mod tag {
    pub(super) const VERSION: u8 = 0xFF;
    pub(super) const PADDING: u8 = b'\0';
    pub(super) const VERIFY_OBJECT_COUNT: u8 = b'?';
    pub(super) const THE_HOLE: u8 = b'-';
    pub(super) const UNDEFINED: u8 = b'_';
    pub(super) const NULL: u8 = b'0';
    pub(super) const TRUE: u8 = b'T';
    pub(super) const FALSE: u8 = b'F';
    pub(super) const INT32: u8 = b'I';
    pub(super) const UINT32: u8 = b'U';
    pub(super) const DOUBLE: u8 = b'N';
    pub(super) const BIGINT: u8 = b'Z';
    pub(super) const UTF8_STRING: u8 = b'S';
    pub(super) const ONE_BYTE_STRING: u8 = b'"';
    pub(super) const TWO_BYTE_STRING: u8 = b'c';
    pub(super) const OBJECT_REFERENCE: u8 = b'^';
    pub(super) const BEGIN_JS_OBJECT: u8 = b'o';
    pub(super) const END_JS_OBJECT: u8 = b'{';
    pub(super) const BEGIN_SPARSE_JS_ARRAY: u8 = b'a';
    pub(super) const END_SPARSE_JS_ARRAY: u8 = b'@';
    pub(super) const BEGIN_DENSE_JS_ARRAY: u8 = b'A';
    pub(super) const END_DENSE_JS_ARRAY: u8 = b'$';
    pub(super) const DATE: u8 = b'D';
    pub(super) const TRUE_OBJECT: u8 = b'y';
    pub(super) const FALSE_OBJECT: u8 = b'x';
    pub(super) const NUMBER_OBJECT: u8 = b'n';
    pub(super) const BIGINT_OBJECT: u8 = b'z';
    pub(super) const STRING_OBJECT: u8 = b's';
    pub(super) const REGEXP: u8 = b'R';
    pub(super) const BEGIN_JS_MAP: u8 = b';';
    pub(super) const END_JS_MAP: u8 = b':';
    pub(super) const BEGIN_JS_SET: u8 = b'\'';
    pub(super) const END_JS_SET: u8 = b',';
    pub(super) const ARRAY_BUFFER: u8 = b'B';
    pub(super) const IMMUTABLE_ARRAY_BUFFER: u8 = b'C';
    pub(super) const RESIZABLE_ARRAY_BUFFER: u8 = b'~';
    pub(super) const ARRAY_BUFFER_TRANSFER: u8 = b't';
    pub(super) const ARRAY_BUFFER_VIEW: u8 = b'V';
    pub(super) const SHARED_ARRAY_BUFFER: u8 = b'u';
    pub(super) const HOST_OBJECT: u8 = b'\\';
    pub(super) const ERROR: u8 = b'r';
}

/// `ErrorTag`: error sub-records.
mod error_tag {
    pub(super) const EVAL_ERROR: u8 = b'E';
    pub(super) const RANGE_ERROR: u8 = b'R';
    pub(super) const REFERENCE_ERROR: u8 = b'F';
    pub(super) const SYNTAX_ERROR: u8 = b'S';
    pub(super) const TYPE_ERROR: u8 = b'T';
    pub(super) const URI_ERROR: u8 = b'U';
    pub(super) const MESSAGE: u8 = b'm';
    pub(super) const CAUSE: u8 = b'c';
    pub(super) const STACK: u8 = b's';
    pub(super) const END: u8 = b'.';
}

/// Native error constructors and their prototype tags; other names deserialize as Error.
const ERROR_PROTOTYPES: [(&str, Native, u8); 6] = [
    ("EvalError", Native::EvalError, error_tag::EVAL_ERROR),
    ("RangeError", Native::RangeError, error_tag::RANGE_ERROR),
    (
        "ReferenceError",
        Native::ReferenceError,
        error_tag::REFERENCE_ERROR,
    ),
    ("SyntaxError", Native::SyntaxError, error_tag::SYNTAX_ERROR),
    ("TypeError", Native::TypeError, error_tag::TYPE_ERROR),
    ("URIError", Native::URIError, error_tag::URI_ERROR),
];

/// `ArrayBufferViewTag` per typed array kind; DataView has its own.
const VIEW_TAGS: [(TypedArrayKind, u8); 12] = [
    (TypedArrayKind::Int8, b'b'),
    (TypedArrayKind::Uint8, b'B'),
    (TypedArrayKind::Uint8Clamped, b'C'),
    (TypedArrayKind::Int16, b'w'),
    (TypedArrayKind::Uint16, b'W'),
    (TypedArrayKind::Int32, b'd'),
    (TypedArrayKind::Uint32, b'D'),
    (TypedArrayKind::Float16, b'h'),
    (TypedArrayKind::Float32, b'f'),
    (TypedArrayKind::Float64, b'F'),
    (TypedArrayKind::BigInt64, b'q'),
    (TypedArrayKind::BigUint64, b'Q'),
];
const DATA_VIEW_TAG: u8 = b'?';
/// `JSArrayBufferViewFlags` bits.
const VIEW_LENGTH_TRACKING: u32 = 1 << 0;
const VIEW_BACKED_BY_RESIZABLE: u32 = 1 << 1;

/// `JSRegExp::Flags` bits by flag character (regexp-flags.h).
const REGEXP_FLAG_BITS: [(char, u32); 9] = [
    ('d', 7),
    ('g', 0),
    ('i', 1),
    ('l', 6),
    ('m', 2),
    ('s', 5),
    ('u', 4),
    ('v', 8),
    ('y', 3),
];
/// The linear-engine flag is accepted only behind a V8 flag Node leaves off.
const REGEXP_LINEAR_BIT: u32 = 6;

/// BigInt bitfield: the sign bit, then the digit storage length in bytes.
const BIGINT_SIGN_BIT: u32 = 1;
const BIGINT_LENGTH_SHIFT: u32 = 1;
const BIGINT_DIGIT_BYTES: usize = 8;

/// Base-128 varints: seven payload bits per byte, high bit continues.
const VARINT_PAYLOAD_BITS: u32 = 7;
const VARINT_PAYLOAD_MASK: u8 = 0x7F;
const VARINT_CONTINUATION: u8 = 0x80;

pub const DESERIALIZATION_ERROR: &str = "Unable to deserialize cloned data.";
const VERSION_ERROR: &str =
    "Unable to deserialize cloned data due to invalid or unsupported version.";
const DETACHED_MESSAGE: &str = "An ArrayBuffer is detached and could not be cloned.";

/// Bytes a serializer appends to. Embedder host-object hooks write to the same output.
pub type WireOutput = Rc<RefCell<Vec<u8>>>;

fn put_varint(output: &WireOutput, mut value: u64) {
    let mut output = output.borrow_mut();
    loop {
        let byte = (value as u8) & VARINT_PAYLOAD_MASK;
        value >>= VARINT_PAYLOAD_BITS;
        if value == 0 {
            output.push(byte);
            return;
        }
        output.push(byte | VARINT_CONTINUATION);
    }
}

fn varint_len(mut value: u64) -> usize {
    let mut length = 1;
    while value >> VARINT_PAYLOAD_BITS != 0 {
        value >>= VARINT_PAYLOAD_BITS;
        length += 1;
    }
    length
}

fn put_tag(output: &WireOutput, tag: u8) {
    output.borrow_mut().push(tag);
}

fn put_zigzag(output: &WireOutput, value: i32) {
    put_varint(
        output,
        u64::from(((value as u32) << 1) ^ ((value >> 31) as u32)),
    );
}

/// Doubles use host byte order, as V8 writes them.
fn put_double(output: &WireOutput, value: f64) {
    output.borrow_mut().extend_from_slice(&value.to_ne_bytes());
}

/// `ValueSerializer::WriteUint32` and friends, for embedder hooks.
pub fn write_uint32(output: &WireOutput, value: u32) {
    put_varint(output, u64::from(value));
}

pub fn write_uint64(output: &WireOutput, value: u64) {
    put_varint(output, value);
}

pub fn write_double(output: &WireOutput, value: f64) {
    put_double(output, value);
}

pub fn write_raw_bytes(output: &WireOutput, bytes: &[u8]) {
    output.borrow_mut().extend_from_slice(bytes);
}

/// Numbers V8 keeps as Smis (any int32 on the 64-bit builds Node ships) serialize as
/// zigzag integers; every other number as a double.
fn smi(value: f64) -> Option<i32> {
    crate::value::exact_int32(value)
}

fn put_number(output: &WireOutput, value: f64) {
    match smi(value) {
        Some(integer) => {
            put_tag(output, tag::INT32);
            put_zigzag(output, integer);
        }
        None => {
            put_tag(output, tag::DOUBLE);
            put_double(output, value);
        }
    }
}

/// One-byte strings when every unit fits a byte; otherwise two-byte, padded so the
/// characters start at an even offset.
fn put_string(output: &WireOutput, units: crate::vm::wtf16::Units<'_>) {
    if units.iter().all(|unit| unit <= u16::from(u8::MAX)) {
        put_tag(output, tag::ONE_BYTE_STRING);
        put_varint(output, units.len() as u64);
        output
            .borrow_mut()
            .extend(units.iter().map(|unit| unit as u8));
        return;
    }
    let byte_length = units.len() * std::mem::size_of::<u16>();
    let start = output.borrow().len();
    if (start + 1 + varint_len(byte_length as u64)) & 1 != 0 {
        put_tag(output, tag::PADDING);
    }
    put_tag(output, tag::TWO_BYTE_STRING);
    put_varint(output, byte_length as u64);
    let mut output = output.borrow_mut();
    for unit in units.iter() {
        output.extend_from_slice(&unit.to_ne_bytes());
    }
}

fn put_bigint_contents(output: &WireOutput, value: &num_bigint::BigInt) {
    let (sign, mut magnitude) = value.to_bytes_le();
    if sign == num_bigint::Sign::NoSign {
        magnitude.clear();
    }
    let digits = magnitude.len().div_ceil(BIGINT_DIGIT_BYTES);
    magnitude.resize(digits * BIGINT_DIGIT_BYTES, 0);
    let negative = u32::from(sign == num_bigint::Sign::Minus);
    put_varint(
        output,
        u64::from(negative | ((magnitude.len() as u32) << BIGINT_LENGTH_SHIFT)),
    );
    output.borrow_mut().extend_from_slice(&magnitude);
}

/// Serialized bytes being read; embedder host-object hooks read from the same input.
pub struct WireInput {
    bytes: Vec<u8>,
    position: usize,
    version: u32,
}

pub type SharedWireInput = Rc<RefCell<WireInput>>;

impl WireInput {
    pub fn new(bytes: Vec<u8>) -> Self {
        Self {
            bytes,
            position: 0,
            version: 0,
        }
    }

    /// The header's format version (0 before `readHeader`).
    pub fn version(&self) -> u32 {
        self.version
    }

    fn peek_tag(&self) -> Option<u8> {
        self.bytes[self.position..]
            .iter()
            .copied()
            .find(|byte| *byte != tag::PADDING)
    }

    fn read_tag(&mut self) -> Option<u8> {
        loop {
            let byte = *self.bytes.get(self.position)?;
            self.position += 1;
            if byte != tag::PADDING {
                return Some(byte);
            }
        }
    }

    /// `ReadVarintLoop`: bits beyond the target width are dropped, and reading stops
    /// once the width is exhausted.
    fn read_varint(&mut self, width_bits: u32) -> Option<u64> {
        let mut value = 0u64;
        let mut shift = 0;
        loop {
            let byte = *self.bytes.get(self.position)?;
            if shift >= width_bits {
                return Some(value);
            }
            value |= u64::from(byte & VARINT_PAYLOAD_MASK) << shift;
            shift += VARINT_PAYLOAD_BITS;
            self.position += 1;
            if byte & VARINT_CONTINUATION == 0 {
                return Some(value);
            }
        }
    }

    pub fn read_uint32(&mut self) -> Option<u32> {
        self.read_varint(u32::BITS).map(|value| value as u32)
    }

    pub fn read_uint64(&mut self) -> Option<u64> {
        self.read_varint(u64::BITS)
    }

    fn read_byte_varint(&mut self) -> Option<u8> {
        self.read_varint(u8::BITS).map(|value| value as u8)
    }

    fn read_zigzag(&mut self) -> Option<i32> {
        let value = self.read_uint32()?;
        Some(((value >> 1) as i32) ^ -((value & 1) as i32))
    }

    pub fn read_double(&mut self) -> Option<f64> {
        let bytes = self
            .bytes
            .get(self.position..self.position + std::mem::size_of::<f64>())?;
        let value = f64::from_ne_bytes(bytes.try_into().ok()?);
        self.position += std::mem::size_of::<f64>();
        Some(if value.is_nan() { f64::NAN } else { value })
    }

    /// Consume `length` raw bytes; their offset in the input.
    pub fn read_raw(&mut self, length: usize) -> Option<usize> {
        let start = self.position;
        if length > self.bytes.len() - start {
            return None;
        }
        self.position += length;
        Some(start)
    }

    fn raw(&mut self, length: usize) -> Option<&[u8]> {
        let start = self.read_raw(length)?;
        Some(&self.bytes[start..start + length])
    }

    fn remaining(&self) -> usize {
        self.bytes.len() - self.position
    }
}

/// Serialization state that persists across `writeValue` calls (V8's `ValueSerializer`):
/// object ids and the transferred-buffer table. Objects it numbers stay rooted until
/// the owner releases it.
pub struct ValueSerializer {
    output: WireOutput,
    ids: HashMap<Value, u32>,
    transfers: HashMap<Value, u32>,
    views_as_host_objects: bool,
    roots: Vec<RootId>,
}

impl ValueSerializer {
    pub fn new(output: WireOutput) -> Self {
        Self {
            output,
            ids: HashMap::new(),
            transfers: HashMap::new(),
            views_as_host_objects: false,
            roots: Vec::new(),
        }
    }

    pub fn output(&self) -> &WireOutput {
        &self.output
    }

    pub fn write_header(&self) {
        put_tag(&self.output, tag::VERSION);
        put_varint(&self.output, u64::from(WIRE_FORMAT_VERSION));
    }

    pub fn set_treat_array_buffer_views_as_host_objects(&mut self, mode: bool) {
        self.views_as_host_objects = mode;
    }
}

/// Deserialization state across `readValue` calls (V8's `ValueDeserializer`).
pub struct ValueDeserializer {
    input: SharedWireInput,
    objects: Vec<Option<RootId>>,
    transfers: HashMap<u32, RootId>,
    roots: Vec<RootId>,
}

impl ValueDeserializer {
    pub fn new(input: SharedWireInput) -> Self {
        Self {
            input,
            objects: Vec::new(),
            transfers: HashMap::new(),
            roots: Vec::new(),
        }
    }

    pub fn input(&self) -> &SharedWireInput {
        &self.input
    }
}

/// The serializer's embedder hooks (V8's `ValueSerializer::Delegate`).
pub trait WriteHooks {
    /// Write a host object's contents after its tag; a returned value is written next,
    /// through this serializer.
    fn write_host_object(
        &mut self,
        vm: &mut Vm,
        program: &ResidualProgram,
        output: &WireOutput,
        object: Value,
    ) -> Result<Option<Value>, JsError>;
    fn shared_array_buffer_id(
        &mut self,
        vm: &mut Vm,
        program: &ResidualProgram,
        buffer: Value,
    ) -> Result<u32, JsError>;
    /// The exception for a value that cannot be cloned.
    fn data_clone_error(
        &mut self,
        vm: &mut Vm,
        program: &ResidualProgram,
        message: &str,
    ) -> JsError;
}

/// The deserializer's embedder hooks (V8's `ValueDeserializer::Delegate`).
/// What a host-object read produced: the object, or a request to read the next value
/// as the object.
pub enum HostObjectRead<T> {
    Object(T),
    NextValue,
}

pub trait ReadHooks {
    fn read_host_object(
        &mut self,
        vm: &mut Vm,
        program: &ResidualProgram,
        input: &SharedWireInput,
    ) -> Result<HostObjectRead<Value>, JsError>;
    fn shared_array_buffer(
        &mut self,
        vm: &mut Vm,
        program: &ResidualProgram,
        id: u32,
    ) -> Result<Value, JsError>;
}

/// Why a read stopped: malformed input, or an exception already thrown.
enum ReadFailure {
    Invalid,
    Thrown(JsError),
}

impl From<JsError> for ReadFailure {
    fn from(error: JsError) -> Self {
        Self::Thrown(error)
    }
}

type Read<T> = Result<T, ReadFailure>;

pub fn valid<T>(value: Option<T>) -> Read<T> {
    value.ok_or(ReadFailure::Invalid)
}

/// A message's serialized form: bytes, plus what crosses outside them — transferred
/// buffer contents (by transfer id) and shared memory blocks (by shared-buffer id).
pub struct SerializedValue {
    bytes: Vec<u8>,
    transferred: Vec<TransferredBuffer>,
    shared: Vec<Arc<SharedBacking>>,
}

impl std::fmt::Debug for SerializedValue {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("SerializedValue")
            .field("bytes", &self.bytes.len())
            .field("transferred", &self.transferred.len())
            .field("shared", &self.shared.len())
            .finish()
    }
}

#[derive(Default)]
struct TransferredBuffer {
    bytes: Vec<u8>,
    max_byte_length: usize,
    resizable: bool,
}

/// Hooks for messages within and between agents (Node's messaging delegate): host
/// objects are the message's transferables by index, shared buffers its shared blocks.
struct MessageHooks {
    host_objects: Vec<Value>,
    shared: Vec<Arc<SharedBacking>>,
}

impl WriteHooks for MessageHooks {
    fn write_host_object(
        &mut self,
        vm: &mut Vm,
        program: &ResidualProgram,
        output: &WireOutput,
        object: Value,
    ) -> Result<Option<Value>, JsError> {
        if let Some(index) = self.host_objects.iter().position(|host| *host == object) {
            write_uint32(output, index as u32);
            return Ok(None);
        }
        let transfer_required = vm.heap.object_record(object).is_some_and(|object| {
            object.structured_serialization()
                == crate::heap::StructuredSerialization::TransferRequired
        });
        Err(vm.data_clone_error(
            program,
            if transfer_required {
                "Object that needs transfer was found in message but not listed in transferList"
            } else {
                "Cannot clone object of unsupported type."
            },
        ))
    }

    fn shared_array_buffer_id(
        &mut self,
        vm: &mut Vm,
        _: &ResidualProgram,
        buffer: Value,
    ) -> Result<u32, JsError> {
        let Some(Cell::ArrayBuffer { bytes, .. }) = vm.heap.get(buffer) else {
            unreachable!("a shared buffer remains an ArrayBuffer");
        };
        let backing = bytes
            .shared_backing()
            .expect("shared buffers own a shared backing");
        if let Some(index) = self
            .shared
            .iter()
            .position(|shared| Arc::ptr_eq(shared, &backing))
        {
            return Ok(index as u32);
        }
        self.shared.push(backing);
        Ok(self.shared.len() as u32 - 1)
    }

    fn data_clone_error(
        &mut self,
        vm: &mut Vm,
        program: &ResidualProgram,
        message: &str,
    ) -> JsError {
        vm.data_clone_error(program, message)
    }
}

impl ReadHooks for MessageHooks {
    fn read_host_object(
        &mut self,
        _: &mut Vm,
        _: &ResidualProgram,
        input: &SharedWireInput,
    ) -> Result<HostObjectRead<Value>, JsError> {
        let index = input.borrow_mut().read_uint32();
        let object = index
            .and_then(|index| self.host_objects.get(index as usize).copied())
            .unwrap_or(Value::UNDEFINED);
        Ok(HostObjectRead::Object(object))
    }

    fn shared_array_buffer(
        &mut self,
        vm: &mut Vm,
        _: &ResidualProgram,
        id: u32,
    ) -> Result<Value, JsError> {
        Ok(match self.shared.get(id as usize) {
            Some(backing) => {
                let backing = backing.clone_for_agent();
                let (maximum, growable) = (backing.maximum(), backing.growable());
                let bytes = crate::heap::BufferBytes::from_shared(backing);
                vm.new_array_buffer_cell(bytes, true, maximum, growable, false)
            }
            None => Value::UNDEFINED,
        })
    }
}

impl Vm {
    fn release_wire_roots(&mut self, roots: &mut Vec<RootId>) {
        for root in roots.drain(..) {
            self.heap.release_root(root);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes(write: impl FnOnce(&WireOutput)) -> Vec<u8> {
        let output = WireOutput::default();
        write(&output);
        output.take()
    }

    #[test]
    fn numbers_match_v8_encodings() {
        assert_eq!(
            bytes(|out| put_number(out, f64::from(1 << 30))),
            [b'I', 0x80, 0x80, 0x80, 0x80, 0x08]
        );
        assert_eq!(bytes(|out| put_number(out, -1.0)), [b'I', 0x01]);
        assert_eq!(bytes(|out| put_number(out, 2f64.powi(31)))[0], b'N');
        assert_eq!(bytes(|out| put_number(out, -0.0))[0], b'N');
    }

    #[test]
    fn bigints_carry_sign_and_byte_length() {
        assert_eq!(bytes(|out| put_bigint_contents(out, &0.into())), [0]);
        assert_eq!(
            bytes(|out| put_bigint_contents(out, &(-1).into())),
            [0x11, 1, 0, 0, 0, 0, 0, 0, 0]
        );
    }

    #[test]
    fn varints_round_trip_and_truncate_like_v8() {
        let encoded = bytes(|out| write_uint64(out, u64::MAX));
        let mut input = WireInput::new(encoded.clone());
        assert_eq!(input.read_uint64(), Some(u64::MAX));
        let mut input = WireInput::new(encoded);
        assert_eq!(input.read_uint32(), Some(u32::MAX));
    }
}
