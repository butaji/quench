//! Prototype links: how a prototype is encoded, decoded and written.

use super::*;

impl Object {
    /// A direct object, the usual prototype, is tested first: its record id and its range's
    /// base alone, before the decode of every other reference family.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::heap::cell) fn encode_proto(proto: Value) -> u32 {
        match proto.direct_object_index() {
            Some(id) if (id as usize) < OBJECT_PROTO_WINDOW => PROTO_OBJECT_RECORD_BASE + id,
            _ => Self::encode_other_proto(proto),
        }
    }

    /// `encode_proto` of a direct array, as every realm's `Array.prototype` is.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::heap::cell) fn encode_array_proto(proto: Value) -> u32 {
        match proto.direct_array_index() {
            Some(id) if (id as usize) < ARRAY_PROTO_WINDOW => PROTO_ARRAY_RECORD_BASE + id,
            _ => Self::encode_proto(proto),
        }
    }

    #[inline]
    pub(in crate::heap::cell) fn encode_other_proto(proto: Value) -> u32 {
        match proto.heap_reference() {
            Some(reference) => Self::encode_referenced_proto(proto, reference),
            None if proto.is_null() => PROTO_NULL,
            None => {
                debug_assert!(proto.is_undefined(), "a prototype is an object or null");
                PROTO_UNDEFINED
            }
        }
    }

    /// The link of a prototype that is a heap record: its window, or an overflow link.
    #[inline]
    fn encode_referenced_proto(proto: Value, reference: HeapReference) -> u32 {
        match reference {
            HeapReference::LegacySlot(index) => windowed(proto, 0, LEGACY_SLOT_CAPACITY, index),
            HeapReference::ObjectRecord(id) => {
                windowed(proto, PROTO_OBJECT_RECORD_BASE, OBJECT_PROTO_WINDOW, id)
            }
            HeapReference::ArrayRecord(id) => {
                windowed(proto, PROTO_ARRAY_RECORD_BASE, ARRAY_PROTO_WINDOW, id)
            }
            HeapReference::FunctionRecord(id) => {
                windowed(proto, PROTO_FUNCTION_RECORD_BASE, FUNCTION_PROTO_WINDOW, id)
            }
            HeapReference::PromiseRecord(id) => {
                windowed(proto, PROTO_PROMISE_RECORD_BASE, PROMISE_PROTO_WINDOW, id)
            }
            HeapReference::IteratorRecord(id) => {
                windowed(proto, PROTO_ITERATOR_RECORD_BASE, ITERATOR_PROTO_WINDOW, id)
            }
            HeapReference::CollectionRecord(id) => windowed(
                proto,
                PROTO_COLLECTION_RECORD_BASE,
                COLLECTION_PROTO_WINDOW,
                id,
            ),
            // A Wasm GC object is a prototype past every window: its link is an overflow link.
            HeapReference::WasmGcRecord(_) => overflow_link(proto),
            reference @ (HeapReference::SymbolRecord(_)
            | HeapReference::AwaitRecord(_)
            | HeapReference::StringRecord(_)
            | HeapReference::V128Record(_)
            | HeapReference::EnvironmentRecord(_)) => {
                object_extras::unreachable_prototype(reference)
            }
        }
    }

    /// The prototype reference as stored (`ProtoLink`), undecoded.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn proto_link(&self) -> ProtoLink {
        ProtoLink(self.meta() & PROTO_INDEX_BITS)
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn proto(&self) -> Value {
        self.proto_link().prototype()
    }

    /// The raw prototype write; `Mutation::set_prototype` notifies first.
    pub(in crate::heap) fn set_proto(&mut self, proto: Value) {
        self.set_meta((self.meta() & !PROTO_INDEX_BITS) | Self::encode_proto(proto));
    }

}
