//! What a compiler needs from the heap: constants that live there (strings, integers too wide to
//! box inline) and the way back to their source form for the proto image. Quoted data needs no
//! heap: it is a Block value, a node of the store the source was read into. The VM implements the
//! trait over its real heap; `ImageHeap` records the objects instead, so a compiler runs without a
//! VM and the image holds each object's source form.

use std::collections::HashMap;

use crate::block::{Atom, Blocks, Ref};
use crate::value::{TAG_BIGINT, TAG_STR, Value};

/// A heap object's source form.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum Source {
    Str(Vec<u8>),
    Int(i64),
}

pub trait Heap {
    /// The interned string `bytes`.
    fn string(&mut self, bytes: &[u8]) -> Value;
    /// The integer `i`, boxed when it does not fit inline.
    fn int(&mut self, i: i64) -> Value;
    /// The source form of the heap value `v` (a string, a boxed integer).
    fn source(&mut self, v: Value) -> Option<Source>;
}

/// The value of `r`, an item of `b`, as a constant: quoted data is the Block itself.
pub fn datum(heap: &mut dyn Heap, b: &Blocks, r: Ref) -> Value {
    match b.atom(r) {
        Atom::Node(n) => Value::block(n),
        Atom::Int(i) => heap.int(i),
        Atom::Float(f) => Value::float(f),
        Atom::Sym(s) | Atom::Str(s) => heap.string(s),
        Atom::Bool(v) => Value::bool(v),
        Atom::Nil => Value::NIL,
    }
}

/// A heap that records its objects: value payloads are indices into `objects`, never addresses.
#[derive(Default)]
pub struct ImageHeap {
    objects: Vec<Source>,
    index: HashMap<(u64, Source), Value>,
}

impl ImageHeap {
    fn record(&mut self, tag: u64, s: Source) -> Value {
        if let Some(&v) = self.index.get(&(tag, s.clone())) {
            return v;
        }
        self.objects.push(s.clone());
        let v = Value((tag << crate::value::PAYLOAD_BITS) | self.objects.len() as u64);
        self.index.insert((tag, s), v);
        v
    }
}

impl Heap for ImageHeap {
    fn string(&mut self, bytes: &[u8]) -> Value {
        self.record(TAG_STR, Source::Str(bytes.to_vec()))
    }

    fn int(&mut self, i: i64) -> Value {
        if Value::int_fits(i) { Value::int(i) } else { self.record(TAG_BIGINT, Source::Int(i)) }
    }

    fn source(&mut self, v: Value) -> Option<Source> {
        let recorded = matches!(v.tag(), TAG_STR | TAG_BIGINT);
        let i = (v.payload() as usize).checked_sub(1).filter(|_| recorded)?;
        self.objects.get(i).cloned()
    }
}
