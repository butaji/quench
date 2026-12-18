//! The compilers' data, built on the heap as a reader recognises each construct: a node is the
//! array table `{tag, line, kids...}`, a list the array of its items, a symbol or string a string,
//! an atom its value. Readers build straight into it (`lua::parse_into`), so no intermediate tree
//! exists; no collection runs while one does (a reader runs no VM code).

use super::Vm;
use crate::heap::str::Str;
use crate::heap::table::Table;
use crate::tree::Build;
use crate::value::{TAG_STR, TAG_TABLE, Value};

/// A node table's tag item (array index).
const TAG_ITEM: i64 = 1;

impl Vm {
    /// The array table `head ++ items`, sized exactly.
    fn array(&mut self, head: &[Value], items: Vec<Value>) -> Value {
        let t = self.heap.table(head.len() + items.len(), 0);
        for (i, v) in head.iter().copied().chain(items).enumerate() {
            // SAFETY: just made, live; nothing collects while it is filled.
            unsafe { (*t).set_int(&mut self.heap, i as i64 + 1, v) };
        }
        Value::ptr(TAG_TABLE, t)
    }
}

impl Build for Vm {
    type T = Value;
    fn node(&mut self, tag: &'static str, line: u32, kids: Vec<Value>) -> Value {
        let head = [self.string(tag.as_bytes()), Value::int(i64::from(line))];
        self.array(&head, kids)
    }
    fn list(&mut self, items: Vec<Value>) -> Value {
        self.array(&[], items)
    }
    fn str(&mut self, b: &[u8]) -> Value {
        self.string(b)
    }
    fn sym(&mut self, s: &str) -> Value {
        self.string(s.as_bytes())
    }
    fn int(&mut self, i: i64) -> Value {
        Vm::int(self, i)
    }
    fn float(&mut self, f: f64) -> Value {
        Value::float(f)
    }
    fn bool(&mut self, b: bool) -> Value {
        Value::bool(b)
    }
    fn nil(&mut self) -> Value {
        Value::NIL
    }
    fn is_node(&self, t: &Value, tags: &[&str]) -> bool {
        if !t.is(TAG_TABLE) {
            return false;
        }
        // SAFETY: a table value references a live table.
        let tag = unsafe { (*t.as_ptr::<Table>()).get_int(TAG_ITEM) };
        tag.is(TAG_STR) && tags.iter().any(|g| Str::bytes(tag.as_ptr()) == g.as_bytes())
    }
}
