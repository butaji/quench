//! Vm dispatch: apply argument lists.

use super::*;

use crate::vm::call_arguments::INLINE_ARGUMENTS;

/// The list an `apply` copies out of its array-like argument (`dense_apply_arguments`).
pub(in crate::vm) type ApplyValues = smallvec::SmallVec<[Value; INLINE_ARGUMENTS]>;

impl Vm {
    /// `CallForwardingArguments` whose argument is the caller's unmaterialized `arguments`:
    /// the intrinsic `apply` of an in-loop user function is pushed with the kept values;
    /// any other call first materializes the object, then proceeds as `Call` (`None`).
    #[inline(never)]
    pub(super) fn forward_activation_arguments(
        &mut self,
        p: &ResidualProgram,
        f: usize,
        i: WideInstruction,
        pc: usize,
        allow_inline_calls: bool,
    ) -> Option<Result<StepResult, JsError>> {
        let last = i.call_window().last()?;
        if self.read(f, last) != Value::UNMATERIALIZED_ARGUMENTS {
            return None;
        }
        if allow_inline_calls && let Some(result) = self.try_inline_call_apply(p, f, i, pc) {
            return Some(result);
        }
        match self.materialize_activation_arguments(p, f) {
            Ok(arguments) => {
                self.write(f, last, arguments);
                None
            }
            Err(error) => Some(Err(error)),
        }
    }

    /// CreateListFromArrayLike for `apply` when it reduces to a copy: null or undefined, a
    /// plain array without holes, or an arguments object whose data `length` covers a
    /// hole-free prefix, neither carrying indexed descriptors or sparse elements. `None`
    /// leaves the list to the generic algorithm, whose reads may run guest code.
    pub(in crate::vm) fn dense_apply_arguments(&self, list: Value) -> Option<ApplyValues> {
        if list.is_null() || list.is_undefined() {
            return Some(ApplyValues::new());
        }
        let object = self.heap.array(list)?;
        if object.has_indexed_descriptors(self.heap.extras_arena()) || self.heap.sparse_length(list).is_some() {
            return None;
        }
        let elements = object.elements_if_backed(self.heap.extras_arena())?;
        let length = if object.is_arguments_object(self.heap.extras_arena()) {
            let attributes =
                self.property_attributes(list, PropertyKey::string(self.atom.length))?;
            if attributes.accessor {
                return None;
            }
            usize::try_from(self.own_property(list, self.atom.length)?.as_int()?).ok()?
        } else {
            elements.len(self.heap.element_arena())
        };
        if length > elements.len(self.heap.element_arena()) {
            return None;
        }
        // One pass copies the prefix and refuses a hole on the way, not a check and then a copy.
        let mut values = ApplyValues::new();
        for value in elements.range(self.heap.element_arena(), 0..length) {
            if value.is_deleted() {
                return None;
            }
            values.push(value);
        }
        Some(values)
    }

    /// The length of `list` where CreateListFromArrayLike reads its first elements as they
    /// are stored: a dense array without holes, or an arguments object that keeps its
    /// template's data `length` (`arguments_object_length`), no indexed descriptor and no
    /// hole below it. A mapped parameter's element holds the parameter's value, as its loads
    /// and stores keep it. `None` for any other list, whose reads may run guest code.
    pub fn dense_list_length(&self, list: Value) -> Option<usize> {
        let array = self.heap.array(list)?;
        if self.heap.sparse_length(list).is_some() {
            return None;
        }
        let elements = array.elements_if_backed(self.heap.extras_arena())?;
        let length = if array.is_arguments_object(self.heap.extras_arena()) {
            if array.has_indexed_descriptors(self.heap.extras_arena()) {
                return None;
            }
            usize::try_from(self.arguments_object_length(list)?.as_int()?).ok()?
        } else {
            elements.len(self.heap.element_arena())
        };
        (length <= elements.len(self.heap.element_arena()) && !elements.range(self.heap.element_arena(), 0..length).any(|value| value.is_deleted()))
            .then_some(length)
    }
}
