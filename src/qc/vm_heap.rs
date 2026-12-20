//! The VM's heap as a compiler's `Heap`, and QuenchCode's kinds of values.

use crate::qc::heap::{Heap, Source};
use crate::value::{FIRST, TAG_BIGINT, TAG_BLOCK, TAG_FUNC, TAG_STR, TAG_TABLE, Value};
use crate::vm::{N, Name, Vm};

impl Heap for Vm {
    fn string(&mut self, bytes: &[u8]) -> Value {
        Vm::string(self, bytes)
    }

    fn int(&mut self, i: i64) -> Value {
        Vm::int(self, i)
    }

    unsafe fn source(&mut self, v: Value) -> Option<Source> {
        // SAFETY: forwarded from the Heap::source caller.
        match (v.tag(), Vm::number(v)) {
            (TAG_STR, _) => self.str_bytes(v).map(|b| Source::Str(b.to_vec())),
            (TAG_BIGINT, Some(N::I(i))) => Some(Source::Int(i)),
            _ => None,
        }
    }
}

impl Vm {
    /// The items of the list `t` (an array table up to its first nil, or a Block).
    pub(crate) fn items(&mut self, t: Value) -> Vec<Value> {
        // SAFETY: internal compiler/runtime callers pass a live value owned by this VM.
        unsafe { self.items_unchecked(t) }
    }

    /// The items of a raw list Value (an array table or a Block).
    ///
    /// # Safety
    /// A table Value must point to a live table owned by this VM. A Block Value must refer to a
    /// valid node in this VM's Block store.
    pub unsafe fn items_unchecked(&mut self, t: Value) -> Vec<Value> {
        let mut out = Vec::new();
        loop {
            let v = self.index_value(t, Value::int(FIRST + out.len() as i64)).unwrap_or(Value::NIL);
            if v.is_nil() {
                return out;
            }
            out.push(v);
        }
    }
}

/// QuenchCode's kind of `v`, as compilers written in QuenchCode test it: a Block is a list, so a
/// table.
#[inline]
pub fn kind(v: Value) -> Name {
    match v.tag() {
        _ if v.is_float() => Name::KindFloat,
        _ if v.is_int() => Name::KindInt,
        TAG_BIGINT => Name::KindInt,
        TAG_STR => Name::KindString,
        TAG_TABLE | TAG_BLOCK => Name::KindTable,
        TAG_FUNC => Name::KindFunction,
        _ if v.is_nil() => Name::KindNil,
        _ if v == Value::TRUE || v == Value::FALSE => Name::KindBoolean,
        _ => Name::KindOther,
    }
}

/// `(= (kind v) K)` for the kind K names: the tag test `kind` would make, with no name built.
#[inline]
pub fn kind_is(v: Value, k: Name) -> bool {
    kind(v) == k
}
