//! value serializer: decode collections (Map and Set records).

use super::*;

/// Slots a Map entry takes in the count the wire writes: its key and its value.
const MAP_ENTRY_SLOTS: u32 = 2;

impl Vm {
    /// `BEGIN_JS_MAP` and `BEGIN_JS_SET`: entries until their end tag, then the count they must match.
    pub(super) fn wire_read_collection<D: ReadHooks + ?Sized>(
        &mut self,
        program: &ResidualProgram,
        deserializer: &mut ValueDeserializer,
        hooks: &mut D,
        tag: u8,
    ) -> Read<Value> {
        let map = tag == tag::BEGIN_JS_MAP;
        let id = Self::wire_reserve_id(deserializer);
        let collection = self.alloc_wire_collection(map);
        let root = self.wire_add_object(deserializer, id, collection);
        let end = if map {
            tag::END_JS_MAP
        } else {
            tag::END_JS_SET
        };
        let mut length = 0u32;
        loop {
            if valid(deserializer.input.borrow().peek_tag())? == end {
                deserializer.input.borrow_mut().read_tag();
                break;
            }
            if map {
                self.wire_read_map_entry(program, deserializer, hooks, root)?;
                length += MAP_ENTRY_SLOTS;
            } else {
                self.wire_read_set_entry(program, deserializer, hooks, root)?;
                length += 1;
            }
        }
        if valid(deserializer.input.borrow_mut().read_uint32())? != length {
            return Err(ReadFailure::Invalid);
        }
        Ok(self.core.heap.root_value(root).unwrap())
    }

    /// An empty Map, or an empty Set when `map` is false.
    fn alloc_wire_collection(&mut self, map: bool) -> Value {
        if map {
            let prototype = self.intrinsic_builtin_prototype(Native::Map);
            self.core
                .heap
                .alloc_map(Self::empty_object(prototype), Default::default())
        } else {
            let prototype = self.intrinsic_builtin_prototype(Native::Set);
            self.core
                .heap
                .alloc_set(Self::empty_object(prototype), Default::default())
        }
    }

    /// One Map entry: its key and value, read in order and stored with `MapSet`.
    fn wire_read_map_entry<D: ReadHooks + ?Sized>(
        &mut self,
        program: &ResidualProgram,
        deserializer: &mut ValueDeserializer,
        hooks: &mut D,
        root: RootId,
    ) -> Read<()> {
        let key = self.wire_read(program, deserializer, hooks)?;
        let key = self.core.heap.root(key);
        let value = self.wire_read(program, deserializer, hooks);
        let key_value = self.core.heap.root_value(key).unwrap();
        self.core.heap.release_root(key);
        let value = value?;
        let collection = self.core.heap.root_value(root).unwrap();
        self.call_collection_native(program, Native::MapSet, collection, &[key_value, value])?;
        Ok(())
    }

    /// One Set member, stored with `SetAdd`.
    fn wire_read_set_entry<D: ReadHooks + ?Sized>(
        &mut self,
        program: &ResidualProgram,
        deserializer: &mut ValueDeserializer,
        hooks: &mut D,
        root: RootId,
    ) -> Read<()> {
        let value = self.wire_read(program, deserializer, hooks)?;
        let collection = self.core.heap.root_value(root).unwrap();
        self.call_collection_native(program, Native::SetAdd, collection, &[value])?;
        Ok(())
    }
}
