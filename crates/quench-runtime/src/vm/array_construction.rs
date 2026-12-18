//! `new Array(...)`: the general construction (ECMA-262 23.1.1.1) and the intrinsic one
//! native code makes in place without running guest code.
use super::*;

impl Vm {
    fn array_prototype_from_new_target(
        &mut self,
        p: &ResidualProgram,
        new_target: Value,
    ) -> Result<Value, JsError> {
        self.prototype_from_new_target(p, new_target, |vm, _, realm| {
            Ok(vm.array_prototype_for_realm(realm))
        })
    }

    /// `new Array(length)` of a Number `length` with `prototype` (ECMA-262 23.1.1.1 step 5):
    /// an array of that length whose elements are all absent; `None` for a length that is no
    /// array length, which throws a RangeError. Out of line: the lane makes it too
    /// (`native_construct_miss`), whose frame then holds none of its temporaries.
    #[inline(never)]
    pub(in crate::vm) fn array_of_length(
        &mut self,
        prototype: Value,
        length: f64,
    ) -> Option<Value> {
        if !length.is_finite()
            || length < 0.0
            || length.fract() != 0.0
            || length > f64::from(u32::MAX)
        {
            return None;
        }
        // A length dense storage holds anyway (`sparse_set_length` materializes it with holes)
        // is one allocation of holes, with no sparse record made and then materialized.
        let length_units = length as usize;
        if length_units <= crate::heap::MAX_DENSE_ARRAY_HOLE_LENGTH {
            return Some(self.heap.alloc_holes_array(prototype, length_units));
        }
        let array = self.heap.alloc_array_of(prototype, &[]);
        self.heap.sparse_set_length(array, length as usize);
        Some(array)
    }

    pub(super) fn construct_array_native(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
        new_target: Value,
    ) -> Result<Value, JsError> {
        let prototype = self.array_prototype_from_new_target(p, new_target)?;
        if let [length] = args
            && let Some(length) = length.as_number()
        {
            return match self.array_of_length(prototype, length) {
                Some(array) => Ok(array),
                None => Err(self.range_error(p, "Invalid array length".into())),
            };
        }

        Ok(self.array_of_values(prototype, args))
    }

    /// `new Array(...args)` with the intrinsic `Array` as its own new target, which runs no
    /// guest code: `construct_array_native`'s array with the callee's own `prototype` data.
    /// `None` for any other callee, a prototype held otherwise, or an invalid length, whose
    /// RangeError the general path throws.
    pub fn intrinsic_array_construction(&mut self, callee: Value, args: &[Value]) -> Option<Value> {
        if !matches!(
            self.heap.function(callee),
            Some(record) if matches!(record.kind(), FunctionKind::Native(Native::Array))
        ) {
            return None;
        }
        self.array_constructor_construction(callee, args)
    }

    /// `intrinsic_array_construction` of a `callee` whose function record is the native `Array`,
    /// which its caller read already.
    pub fn array_constructor_construction(&mut self, callee: Value, args: &[Value]) -> Option<Value> {
        // This realm's `Array` has a non-writable, non-configurable `prototype` that is the realm's
        // Array.prototype, so the realm's intrinsic prototype is read with no lookup on the callee.
        if self.realm_array_constructor(callee) && self.object_data(self.proto.array).is_some() {
            return self.array_with_prototype(self.proto.array, args);
        }
        self.array_construction_by(callee, args)
    }

    /// `construct_array_native`'s array for `new_target` whose own `prototype` data names an
    /// object (a class extending `Array` passes itself), which runs no guest code; `None`
    /// where the general path must read it or throw.
    pub fn array_construction_by(&mut self, new_target: Value, args: &[Value]) -> Option<Value> {
        let prototype_atom = self.prototype_atom();
        let prototype = self
            .own_function_prototype_data(new_target, prototype_atom)
            .filter(|prototype| self.object_data(*prototype).is_some())?;
        self.array_with_prototype(prototype, args)
    }

    /// `construct_array_native`'s array of `prototype` for `args`: `new Array(length)` for one Number
    /// argument (`None` for an invalid length), else the array of the values.
    fn array_with_prototype(&mut self, prototype: Value, args: &[Value]) -> Option<Value> {
        match args {
            [length] if let Some(length) = length.as_number() => {
                self.array_of_length(prototype, length)
            }
            _ => Some(self.array_of_values(prototype, args)),
        }
    }

    /// The array of `values` with `prototype`, copied once from the argument slice into its
    /// elements (`alloc_literal_array_from_parts`), with no intermediate `Vec`. Out of line: the
    /// cell it builds lives in its own frame, not its caller's.
    #[inline(never)]
    fn array_of_values(&mut self, prototype: Value, values: &[Value]) -> Value {
        self.heap
            .alloc_literal_array_from_parts(prototype, &[values])
    }
}
