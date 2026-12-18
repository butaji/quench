//! What a compiler needs from the heap: constants that live there (strings, quoted data, integers
//! too wide to box inline), and the way back to their source form for the proto image. The VM
//! implements it over its real heap; `ImageHeap` records the objects instead, so the build step
//! compiles without a VM and the image holds each object's source form.

use std::collections::HashMap;

use crate::tree::Tree;
use crate::value::{TAG_BIGINT, TAG_STR, TAG_TABLE, Value};

pub trait Heap {
    /// The interned string `bytes`.
    fn string(&mut self, bytes: &[u8]) -> Value;
    /// `t` as data: a list is a 1-based array table, a symbol an interned string.
    fn datum(&mut self, t: &Tree) -> Value;
    /// The source form of the heap value `v` (a string, a datum table, a boxed integer).
    fn tree(&mut self, v: Value) -> Option<Tree>;
}

/// The data form of an atom that needs no heap object, or `None`.
pub fn inline_atom(t: &Tree) -> Option<Value> {
    Some(match *t {
        Tree::Int(i) if Value::int_fits(i) => Value::int(i),
        Tree::Float(f) => Value::float(f),
        Tree::Bool(b) => Value::bool(b),
        Tree::Nil => Value::NIL,
        _ => return None,
    })
}

/// `t` as the heap holds it: symbols are strings.
pub fn as_data(t: &Tree) -> Tree {
    match t {
        Tree::Sym(s) => Tree::Str(s.as_bytes().to_vec()),
        Tree::List(items) => Tree::List(items.iter().map(as_data).collect()),
        _ => t.clone(),
    }
}

/// A heap that records its objects: value payloads are indices into `objects`, never addresses.
#[derive(Default)]
pub struct ImageHeap {
    objects: Vec<Tree>,
    strings: HashMap<Vec<u8>, Value>,
}

impl ImageHeap {
    fn record(&mut self, tag: u64, t: Tree) -> Value {
        self.objects.push(t);
        Value((tag << crate::value::PAYLOAD_BITS) | self.objects.len() as u64)
    }
}

impl Heap for ImageHeap {
    fn string(&mut self, bytes: &[u8]) -> Value {
        if let Some(&v) = self.strings.get(bytes) {
            return v;
        }
        let v = self.record(TAG_STR, Tree::Str(bytes.to_vec()));
        self.strings.insert(bytes.to_vec(), v);
        v
    }

    fn datum(&mut self, t: &Tree) -> Value {
        if let Some(v) = inline_atom(t) {
            return v;
        }
        match t {
            Tree::Str(s) => self.string(s),
            Tree::Sym(s) => self.string(s.as_bytes()),
            Tree::Int(_) => self.record(TAG_BIGINT, t.clone()),
            _ => self.record(TAG_TABLE, as_data(t)),
        }
    }

    fn tree(&mut self, v: Value) -> Option<Tree> {
        let recorded = matches!(v.tag(), TAG_STR | TAG_TABLE | TAG_BIGINT);
        let i = (v.payload() as usize).checked_sub(1).filter(|_| recorded)?;
        self.objects.get(i).cloned()
    }
}
