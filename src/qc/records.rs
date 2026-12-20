//! Temporary tuples of a native generating extension. A run owns two growable buffers,
//! released after its output has been materialized. Named and sparse fields use ordinary VM
//! tables so they keep the VM's key semantics.

use crate::value::{FIRST, Value};
use crate::vm::Vm;

/// Records are for temporary compiler output. Keep vectors compact and send sparse or very large
/// integer keys to the ordinary hash part instead of allocating up to the key.
const MAX_INLINE_ITEMS: usize = 1 << 20;

#[derive(Default)]
pub struct Records {
    spans: Vec<Span>,
    values: Vec<Value>,
}

#[derive(Clone, Copy)]
struct Span {
    start: usize,
    len: usize,
    capacity: usize,
    fields: Value,
}

impl Records {
    pub fn push(&mut self, items: &[Value]) -> Value {
        let id = self.spans.len();
        let start = self.values.len();
        self.values.extend_from_slice(items);
        self.spans.push(Span {
            start,
            len: items.len(),
            capacity: items.len(),
            fields: Value::NIL,
        });
        Value::record(id)
    }

    pub fn items(&self, id: usize) -> &[Value] {
        let s = self.spans[id];
        &self.values[s.start..s.start + s.len]
    }

    pub fn roots(&self, marker: &mut crate::heap::gc::Marker) {
        marker.values(&self.values);
        for span in &self.spans {
            marker.value(span.fields);
        }
    }

    fn set(&mut self, id: usize, index: usize, value: Value) -> bool {
        let mut s = self.spans[id];
        // Match table array behavior: nil does not extend the sequence, and large gaps go to the hash part.
        if index >= s.len && value.is_nil() {
            return true;
        }
        if index >= MAX_INLINE_ITEMS || (index > s.len && (!s.fields.is_nil() || index - s.len > 16)) {
            return false;
        }
        if index >= s.capacity {
            let cap = (index + 1).next_power_of_two().min(MAX_INLINE_ITEMS);
            let start = self.values.len();
            if s.start + s.capacity != start {
                self.values.extend_from_within(s.start..s.start + s.len);
                s.start = start;
            }
            self.values.resize(s.start + cap, Value::NIL);
            s.capacity = cap;
        }
        self.values[s.start + index] = value;
        if index >= s.len {
            s.len = index + 1;
        } else if value.is_nil() && index + 1 == s.len {
            while s.len > 0 && self.values[s.start + s.len - 1].is_nil() {
                s.len -= 1;
            }
        }
        self.spans[id] = s;
        true
    }

    pub fn fields(&self, id: usize) -> Value {
        self.spans[id].fields
    }

    /// Copies a scratch record graph to heap tables before the scratch arena drops. Ordinary
    /// tables are left alone; records only occur in the generated compiler's temporary tuples.
    pub fn materialize(&self, vm: &mut Vm, value: Value) -> Result<Value, Value> {
        self.materialize_inner(vm, value, &mut std::collections::HashMap::new())
    }

    fn materialize_inner(
        &self,
        vm: &mut Vm,
        value: Value,
        seen: &mut std::collections::HashMap<u64, Value>,
    ) -> Result<Value, Value> {
        let Some(id) = value.record_id() else {
            return Ok(value);
        };
        if let Some(&copy) = seen.get(&value.0) {
            return Ok(copy);
        }
        let copy = vm.table();
        seen.insert(value.0, copy);
        let items = self.items(id);
        for (i, item) in items.iter().copied().enumerate() {
            let item = self.materialize_inner(vm, item, seen)?;
            if !item.is_nil() {
                vm.set(copy, Value::int((i + 1) as i64), item)?;
            }
        }
        let fields = self.fields(id);
        if fields.is(crate::value::TAG_TABLE) {
            let mut at = Value::NIL;
            while let Some((k, v)) = vm.next(fields, at)? {
                let next = k;
                let k = self.materialize_inner(vm, k, seen)?;
                let v = self.materialize_inner(vm, v, seen)?;
                vm.set(copy, k, v)?;
                at = next;
            }
        }
        Ok(copy)
    }
}

impl Vm {
    pub(crate) fn record_get(&mut self, id: usize, key: Value) -> Value {
        let records = self.host.records.as_ref().unwrap();
        if key.is_int() && key.as_int() >= FIRST {
            if let Some(&v) = records.items(id).get((key.as_int() - FIRST) as usize) {
                return v;
            }
        }
        let fields = records.spans[id].fields;
        self.get(fields, key)
    }

    pub(crate) fn record_put(&mut self, id: usize, key: Value, value: Value) -> Result<(), Value> {
        if key.is_int() && key.as_int() >= FIRST {
            let i = (key.as_int() - FIRST) as usize;
            if self.host.records.as_mut().unwrap().set(id, i, value) {
                // If this was previously a sparse entry, the vector now owns the key.
                let fields = self.host.records.as_ref().unwrap().fields(id);
                if fields.is(crate::value::TAG_TABLE) {
                    self.set(fields, key, Value::NIL)?;
                }
                return Ok(());
            }
        }
        let mut fields = self.host.records.as_ref().unwrap().spans[id].fields;
        if fields.is_nil() {
            fields = self.table();
            self.host.records.as_mut().unwrap().spans[id].fields = fields;
        }
        self.set(fields, key, value)
    }

    pub(crate) fn copy_record(&mut self, id: usize) -> Value {
        let records = self.host.records.as_mut().unwrap();
        let s = records.spans[id];
        let start = records.values.len();
        records.values.extend_from_within(s.start..s.start + s.len);
        let fields = if s.fields.is_nil() {
            Value::NIL
        } else {
            // SAFETY: the record roots its field table until the compiler returns.
            Value::ptr(crate::value::TAG_TABLE, unsafe {
                self.heap.table_copy(s.fields.as_ptr())
            })
        };
        records.spans.push(Span {
            start,
            len: s.len,
            capacity: s.len,
            fields,
        });
        Value::record(records.spans.len() - 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sparse_fields_and_cycles_survive_materialization() {
        let mut vm = Vm::new();
        let records = vm.host.records.insert(Records::default());
        let child = records.push(&[Value::int(7)]);
        let root = records.push(&[child, child]);
        let far = Value::int(1 << 30);
        let name = vm.string(b"parent");
        vm.block_put(child, far, Value::int(9)).unwrap();
        vm.block_put(child, name, root).unwrap();
        assert_eq!(vm.block_len(child), 1);
        let records = vm.host.records.take().unwrap();
        let result = records.materialize(&mut vm, root).unwrap();
        let first = vm.get(result, Value::int(1));
        assert_eq!(first.0, vm.get(result, Value::int(2)).0);
        assert_eq!(vm.get(first, name).0, result.0);
        assert_eq!(vm.get(first, far).as_int(), 9);
    }

    #[test]
    fn copying_and_truncating_leave_the_original_intact() {
        let mut vm = Vm::new();
        let records = vm.host.records.insert(Records::default());
        let source = records.push(&[Value::int(1), Value::int(2)]);
        let copy = vm.copy_record(source.record_id().unwrap());
        vm.block_put(copy, Value::int(2), Value::NIL).unwrap();
        vm.block_put(copy, Value::int(3), Value::NIL).unwrap();
        assert_eq!(vm.block_len(copy), 1);
        assert_eq!(vm.block_len(source), 2);
        assert_eq!(vm.block_get(source, Value::int(2)).as_int(), 2);
    }
}
