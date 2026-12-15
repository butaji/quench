use super::*;

#[quench_macros::ext(CompiledBaseBodyData)]
impl Vm {
    /// The bits of `object`'s own data property `atom`: `None` for an absent name, or where the shape may hold accessors
    /// (`shape_may_have_accessors`), whose slot is no data value.
    fn own_data_bits(&self, object: Value, atom: Atom) -> Option<u64> {
        let data = self.object_data(object)?;
        if self.shape_may_have_accessors(data.shape()) {
            return None;
        }
        let slot = self.shape_slot(data.shape(), atom)?;
        self.heap_reads()
            .property_get(data, slot.index())
            .map(|value| value.to_bits())
    }
}
