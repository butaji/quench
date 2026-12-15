//! The typed element rows on the concrete stage, per kind, against Rust's own conversions of the
//! element's bytes: a frame that kept a typed view answers `ElementRead` and `ElementWrite`; and
//! the view proof over the native record a published typed array has, per kind.

use super::element_rows::ElementView;
use super::test_words::{READ, WRITE};
use super::typed_elements::{NativeKind, TypedView, ViewKind, typed_read, typed_read_integer};
use super::typed_view::{
    TypedRecords, ViewAccess, concrete_typed_read, concrete_typed_view, prove_typed_view,
};
use super::*;
use crate::Value;
use crate::bytecode::Operand;
use crate::heap::TypedArrayKind as Kind;
use crate::heap::{BufferBytes, BufferViewObject, Cell, Heap, Object, ViewLength};
use crate::typed_ir::{IntRange, Type};
mod element_reads_and_stores;
mod proofs;

/// A frame holding a typed view over `bytes`: register 0 is the array, 1 the int32 key, 2 the
/// Number (its `f64` bits) a store writes.
struct Typed {
    registers: [u64; 3],
    view: TypedView<u64>,
}

impl Frame<Concrete<Arenas>> for Typed {
    type Fact = ();
    type Control = Edge;
    fn fact(&self, _register: Register) {}
    fn read(&mut self, _stage: &mut Concrete<Arenas>, register: Register) -> u64 {
        self.registers[usize::from(register)]
    }
    fn write(&mut self, _stage: &mut Concrete<Arenas>, register: Register, value: u64, _fact: ()) {
        self.registers[usize::from(register)] = value;
    }
    fn this(&mut self, _stage: &mut Concrete<Arenas>) -> u64 {
        Value::DELETED.to_bits()
    }
    fn define_this(&mut self, _stage: &mut Concrete<Arenas>, _destination: Register, _this: u64) {}
    fn constant(&mut self, _stage: &mut Concrete<Arenas>, constant: Constant) -> (u64, ()) {
        (constant.value.to_bits(), ())
    }
    fn truthiness(&mut self, _stage: &mut Concrete<Arenas>, _register: Register) -> Option<bool> {
        None
    }
    fn branch(&mut self, _stage: &mut Concrete<Arenas>, condition: bool) -> Edge {
        if condition {
            Edge::Target
        } else {
            Edge::Following
        }
    }
    fn jump(&mut self, _stage: &mut Concrete<Arenas>) -> Edge {
        Edge::Target
    }
    fn boolean(&mut self, _stage: &mut Concrete<Arenas>, condition: bool) -> (u64, ()) {
        (Value::boolean(condition).to_bits(), ())
    }
}

impl GlobalFrame<Concrete<Arenas>> for Typed {}

impl EnvironmentFrame<Concrete<Arenas>> for Typed {}
impl crate::staged::HostStepFrame<Concrete<Arenas>> for Typed {}

impl PropertyFrame<Concrete<Arenas>> for Typed {
    type Plans = NoPlans;
    fn plans(&self) -> NoPlans {
        NoPlans
    }
    fn value_fact(&self, _register: Register) -> Type {
        Type::NUMBER
    }
}

impl ElementFrame<Concrete<Arenas>> for Typed {
    fn kept_view(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        _base: u64,
        _writable: bool,
    ) -> Option<ElementView<u64>> {
        Some(ElementView::Typed(self.view))
    }
}

impl crate::staged::CallFrame<Concrete<Arenas>> for Typed {}

impl crate::staged::AllocationFrame<Concrete<Arenas>> for Typed {}

impl ArithFrame<Concrete<Arenas>> for Typed {
    fn int_operand(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        _operand: Operand,
        _miss: (),
    ) -> Option<crate::staged::Int32<u64>> {
        unreachable!("no int32 operand")
    }
    fn number_operand(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        _operand: Operand,
        _miss: (),
    ) -> Option<crate::staged::Float64<u64>> {
        Some(crate::staged::Float64::by_fact(
            self.registers[2],
            crate::staged::NumberFact::float64_home(),
        ))
    }
    fn prove_number(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        _register: Register,
        _miss: (),
    ) -> Option<()> {
        None
    }
    fn miss(&self) {}
    fn int_fact(&self) {}
    fn number_fact(&self) {}
}

impl NumericFrame<Concrete<Arenas>> for Typed {}

/// The kinds the rows address, each with the Number its element holds (`read`) and the bytes a
/// store of a Number leaves (`written`), by Rust's conversions.
const KINDS: [Kind; 9] = [
    Kind::Uint8,
    Kind::Uint8Clamped,
    Kind::Int8,
    Kind::Uint16,
    Kind::Int16,
    Kind::Int32,
    Kind::Uint32,
    Kind::Float32,
    Kind::Float64,
];

/// The Number the element of `kind` at the start of `bytes` holds.
fn read(kind: Kind, bytes: &[u8]) -> f64 {
    let word = |count: usize| -> [u8; 8] {
        let mut word = [0; 8];
        word[..count].copy_from_slice(&bytes[..count]);
        word
    };
    match kind {
        Kind::Uint8 | Kind::Uint8Clamped => f64::from(bytes[0]),
        Kind::Int8 => f64::from(bytes[0] as i8),
        Kind::Uint16 => f64::from(u16::from_ne_bytes([bytes[0], bytes[1]])),
        Kind::Int16 => f64::from(i16::from_ne_bytes([bytes[0], bytes[1]])),
        Kind::Int32 => f64::from(i32::from_ne_bytes(word(4)[..4].try_into().unwrap())),
        Kind::Uint32 => f64::from(u32::from_ne_bytes(word(4)[..4].try_into().unwrap())),
        Kind::Float32 => f64::from(f32::from_ne_bytes(word(4)[..4].try_into().unwrap())),
        _ => f64::from_ne_bytes(word(8)),
    }
}

/// The bytes of one element of `kind` after a store of `number`.
fn written(kind: Kind, number: f64) -> Vec<u8> {
    let integer = crate::units::to_int32(number);
    match kind {
        Kind::Uint8 | Kind::Int8 => vec![integer as u8],
        Kind::Uint8Clamped => vec![if number.is_nan() {
            0
        } else {
            number.clamp(0.0, 255.0).round_ties_even() as u8
        }],
        Kind::Uint16 | Kind::Int16 => (integer as u16).to_ne_bytes().to_vec(),
        Kind::Int32 | Kind::Uint32 => integer.to_ne_bytes().to_vec(),
        Kind::Float32 => (number as f32).to_ne_bytes().to_vec(),
        _ => number.to_ne_bytes().to_vec(),
    }
}

/// The row `operation` over `kind`'s elements, `count` of them at `bytes`.
fn run(
    kind: Kind,
    bytes: &mut [u8],
    (key, number): (i32, f64),
    operation: Operation<u64, ()>,
) -> Option<u64> {
    let view = TypedView {
        values: bytes.as_mut_ptr() as u64,
        length: (bytes.len() / kind.width()) as u64,
        kind: ViewKind::Dynamic(kind as u64),
        within: false,
    };
    let mut frame = Typed {
        registers: [
            Value::UNDEFINED.to_bits(),
            Value::integer(key).to_bits(),
            number.to_bits(),
        ],
        view,
    };
    let heap = Heap::new();
    match step(&mut Concrete::reading(&heap), &mut frame, operation) {
        Step::Value(word) => Some(word),
        Step::Unresolved => None,
        Step::Control(_) => unreachable!("an element access transfers no control"),
    }
}

/// Elements of `kind` filled with a pattern whose bytes are all distinct and high.
fn pattern(kind: Kind) -> Vec<u8> {
    (0..kind.width() * 3)
        .map(|byte| 0xF0_u8.wrapping_add(byte as u8 * 7))
        .collect()
}

/// A typed array of `kind` over a new buffer holding `bytes`, and that buffer, in `heap`.
fn typed_array(heap: &mut Heap, kind: Kind, bytes: Vec<u8>) -> (Value, Value) {
    let length = bytes.len() / kind.width();
    let buffer = heap.alloc(Cell::ArrayBuffer {
        object: Box::new(Object::new(Value::NULL)),
        bytes: BufferBytes::from(bytes),
        shared: false,
        detached: false,
        max_byte_length: 0,
        resizable: false,
        immutable: false,
    });
    let record = Box::new(BufferViewObject {
        native: crate::heap::NativeView::typed(kind),
        object: Object::new(Value::NULL),
        offset: 0,
    });
    (
        heap.alloc(Cell::TypedArray {
            object: record,
            buffer,
            length: ViewLength::fixed(length),
        }),
        buffer,
    )
}

/// Publishes the typed array `array` over `buffer`'s bytes, `unshared` or not, as the VM does.
fn publish(heap: &mut Heap, (array, buffer): (Value, Value), unshared: bool) {
    let Some(Cell::ArrayBuffer { bytes, .. }) = heap.get_mut(buffer) else {
        unreachable!("a buffer")
    };
    let store = bytes
        .mut_in_lane()
        .expect("a buffer no other handle shares");
    let (data, length) = (store.as_mut_ptr(), store.len());
    let Some(Cell::TypedArray { object, .. }) = heap.get_mut(array) else {
        unreachable!("a typed array")
    };
    let width = object.native.kind().width();
    object
        .native
        .publish(data, (length / width) as u32, unshared);
}

/// The proof of `base` for `access` over `heap`'s records.
fn proof(heap: &Heap, base: Value, access: ViewAccess) -> Option<TypedView<u64>> {
    let (directory, pages) = heap.typed_view_directory();
    let records = TypedRecords {
        directory: directory.addr() as u64,
        pages: pages as u64,
        relocations: crate::heap::buffer_relocations_address().addr() as u64,
    };
    prove_typed_view(
        &mut Concrete::new(),
        records,
        base.to_bits(),
        access,
        (),
    )
}

/// How often a proof is tried again: another test's buffer event, which the process's count
/// shares, makes a view stale between its publication and its proof.
const TRIES: usize = 64;

/// The proof after a publication, as often as such an event intervenes.
fn proved(heap: &mut Heap, array: (Value, Value), access: ViewAccess) -> Option<TypedView<u64>> {
    (0..TRIES).find_map(|_| {
        publish(heap, array, true);
        proof(heap, array.0, access)
    })
}

#[test]
fn element_types_are_the_kinds_exact_integer_ranges_and_numbers_for_floats() {
    let type_of = |kind| NativeKind::new(kind).expect("a native kind").element_type();
    let range = |min, max| Type::int(IntRange { min, max });
    assert_eq!(type_of(Kind::Uint8), range(0, 255));
    assert_eq!(type_of(Kind::Uint8Clamped), range(0, 255));
    assert_eq!(type_of(Kind::Int8), range(-128, 127));
    assert_eq!(type_of(Kind::Uint16), range(0, 65535));
    assert_eq!(type_of(Kind::Int16), range(-32768, 32767));
    assert_eq!(type_of(Kind::Int32), Type::INT32);
    assert_eq!(type_of(Kind::Uint32), range(0, i64::from(u32::MAX)));
    assert!(!type_of(Kind::Uint32).is_int32() && type_of(Kind::Uint32).is_subtype(Type::NUMBER));
    assert_eq!(type_of(Kind::Float32), Type::NUMBER);
    assert_eq!(type_of(Kind::Float64), Type::NUMBER);
}

#[test]
fn int32_kinds_are_the_int32_element_types() {
    for kind in Kind::ALL {
        if let Some(native) = NativeKind::new(kind) {
            assert_eq!(
                native.is_int32(),
                native.element_type().is_int32(),
                "{kind:?}"
            );
        }
    }
}
