//! What a compiler needs from the heap: constants that live there (strings, integers too wide to
//! box inline) and the way back to their source form for the proto image. Quoted data needs no
//! heap: it is a Block value, a node of the store the source was read into. The VM implements the
//! trait over its real heap; the proto image holds each object's source form.

/// A heap object's source form.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum Source {
    Str(Vec<u8>),
    Int(i64),
}

pub trait Heap {
    /// The interned string `bytes`.
    fn string(&mut self, bytes: &[u8]) -> crate::value::Value;
    /// The integer `i`, boxed when it does not fit inline.
    fn int(&mut self, i: i64) -> crate::value::Value;
    /// The source form of a raw heap value (a string or boxed integer).
    ///
    /// # Safety
    /// If `v` is a heap pointer, it must be live and owned by this heap.
    unsafe fn source(&mut self, v: crate::value::Value) -> Option<Source>;
}
