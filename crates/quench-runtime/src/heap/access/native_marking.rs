//! Heap access: native marking.

use super::*;

impl Heap {
    /// `array_record_base` untested, for a read that proves its receiver a direct array before
    /// it addresses the table.
    #[inline(always)]
    pub fn live_array_records(&self) -> *const ArrayObject {
        self.array_records.live_base()
    }

    /// `object_record_base` untested, for a read that proves its receiver a direct object before
    /// it addresses the table (`object_record_by_id`'s contract).
    #[inline(always)]
    pub fn live_object_records(&self) -> *const Object {
        self.object_records.live_base()
    }

    /// Object mark blocks used by no-safepoint native write-barrier guards.
    pub fn native_object_mark_blocks(&self) -> (*const u8, usize) {
        self.object_records.native_mark_blocks()
    }

    /// The object space's allocation cursor (`records::RecordCursor`), which an inline allocation
    /// reads and bumps (`NATIVE_RECORD_CURSOR_LAYOUT`). It is a field of this heap, which stays
    /// where it is while the VM runs; a native entry rereads it with the other record bases.
    pub fn native_object_cursor(&self) -> usize {
        std::ptr::addr_of!(self.object_records.cursor) as usize
    }

    /// The array space's allocation cursor, read and bumped by an inline empty array allocation,
    /// as `native_object_cursor` is for objects.
    pub fn native_array_cursor(&self) -> usize {
        std::ptr::addr_of!(self.array_records.cursor) as usize
    }

    /// Array mark blocks, which a native store of a reference into an array's elements reads
    /// (`staged::barrier::unmarked`, the array records' list in the dispatch head).
    pub fn native_array_mark_blocks(&self) -> (*const u8, usize) {
        self.array_records.native_mark_blocks()
    }

    /// Function mark blocks, which a native store into a function's own properties reads.
    pub fn native_function_mark_blocks(&self) -> (*const u8, usize) {
        self.function_records.native_mark_blocks()
    }

    /// The current base and length of out-of-line ordinary-object property values.
    ///
    /// Native readers may use these only during synchronous no-safepoint execution and must
    /// bounds-check every slot. Compaction relocates property ranges; the ordinary
    /// allocation fallback may also move the base when the arena grows.
    pub fn native_property_values(&self) -> (*const Value, usize) {
        self.properties.native_values()
    }

    /// Every live function record (`Vm::held_host_operations`).
    pub(crate) fn for_each_live_function_record(
        &self,
        mut visit: impl FnMut(u32, &FunctionRecord),
    ) {
        self.function_records
            .for_each_live(|record_id, function| visit(record_id, function));
    }

    /// Every live object record, for a diagnostics census (`Vm::field_site_report`).
    pub(crate) fn for_each_live_object_record(&self, mut visit: impl FnMut(&Object)) {
        self.object_records.for_each_live(|_, object| visit(object));
    }

    pub(in crate::heap) fn for_each_live_value(&self, mut visit: impl FnMut(Value)) {
        for (family, handle) in self.record_families() {
            family.for_each_live_id(&mut |record_id| visit(handle(record_id)));
        }
        for (index, slot) in self.slots.iter().enumerate() {
            if slot.is_live() {
                visit(Value::heap(index as u32));
            }
        }
    }
}
