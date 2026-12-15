//! ToPrimitive's proofs that a value's conversion runs no guest code: no `@@toPrimitive` to
//! call, and the realm's intrinsic `valueOf` and `toString` answering an ordinary object's
//! `"[object Object]"` (the fuses of `IntactFuse`).

use super::*;
use crate::code_dependencies::IntactFuse;

impl Vm {
    /// Whether ToPrimitive finds no `@@toPrimitive` on `value` without reading any property: an
    /// ordinary object whose prototype is this realm's `Object.prototype`, which keeps none
    /// (`IntactFuse::ObjectToPrimitiveAbsent`), with no own `@@toPrimitive` in its layout and no
    /// side descriptors that could hold one.
    pub(super) fn is_to_primitive_absent(&mut self, value: Value) -> bool {
        let Some(symbol) = self.well_known_symbols.get(WellKnownSymbol::ToPrimitive) else {
            return false;
        };
        if matches!(self.heap.get(value), Some(Cell::Proxy { .. })) {
            return false;
        }
        let Some(object) = self.heap.object(value) else {
            return false;
        };
        if object.proto() != self.proto.object
            || !self.lacks_own_keys(object, &[PropertyKey::symbol(symbol)])
        {
            return false;
        }
        self.fuse_intact(IntactFuse::ObjectToPrimitiveAbsent)
    }

    /// Whether `object` keeps none of `keys` in its layout, and has no side descriptors that
    /// could hold one the layout lacks.
    fn lacks_own_keys(&self, object: &Object, keys: &[PropertyKey]) -> bool {
        !object.has_side_descriptors(self.heap.extras_arena())
            && keys
                .iter()
                .all(|&key| self.property_shape_slot(object.shape(), key).is_none())
    }

    /// Whether ToPrimitive of `value` answers `"[object Object]"` without running guest code: an
    /// ordinary object (not an array, function, arguments object, Error or boxed primitive) whose
    /// prototype is this realm's `Object.prototype`, with no own `valueOf`, `toString` or
    /// `@@toStringTag`, while those three of `Object.prototype` hold (`IntactFuse::ObjectToString`,
    /// `ObjectValueOf`, `ObjectToStringTagAbsent`). `valueOf` answers the object itself, which
    /// ToPrimitive skips, so the answer is `toString`'s, the builtin tag of an ordinary object.
    pub(super) fn plain_object_to_primitive_intact(&mut self, value: Value) -> bool {
        let Some(object) = self.heap.object_record(value) else {
            return false;
        };
        let Some(tag) = self.well_known_symbols.get(WellKnownSymbol::ToStringTag) else {
            return false;
        };
        let keys = [
            PropertyKey::string(self.atom.runtime.to_string),
            PropertyKey::string(self.atom.runtime.value_of),
            PropertyKey::symbol(tag),
        ];
        if object.proto() != self.proto.object
            || object.is_arguments_object(self.heap.extras_arena())
            || object.has_error_data(self.heap.extras_arena())
            || !self.lacks_own_keys(object, &keys)
            || self.heap.array(value).is_some()
            || self.heap.is_function_value(value)
            || self.boxed_primitive_value(value).is_some()
        {
            return false;
        }
        self.fuse_intact(IntactFuse::ObjectToString)
            && self.fuse_intact(IntactFuse::ObjectValueOf)
            && self.fuse_intact(IntactFuse::ObjectToStringTagAbsent)
    }
}
