use super::*;

mod array_literals;
mod dense_storage;
mod element;
mod element_reads;
mod element_writes;
mod keys;

/// The array length the MUTABLE-ARRAY trace reports, when the trace is on.
const TRACED_ARRAY_LENGTH: usize = 16900;

#[inline(always)]
#[track_caller]
pub fn mutable_array_elements<'a>(
    elements: &'a mut crate::heap::ArrayElements,
    arena: &mut crate::heap::ElementArena,
) -> &'a mut crate::heap::UniqueElements {
    if quench_runtime_trace_on() && elements.len(arena) == TRACED_ARRAY_LENGTH {
        let caller = std::panic::Location::caller();
        eprintln!(
            "MUTABLE-ARRAY double={} at {}:{}",
            elements.is_double(arena),
            caller.file(),
            caller.line()
        );
    }
    elements.make_mut(arena)
}

fn quench_runtime_trace_on() -> bool {
    crate::trace::Channel::JsJit.on()
}

/// `elements`' value at `index`, below its length, set in place where the backing takes it —
/// a Number into a double one (`replace_in_place`), which keeps it double — and by a copy
/// otherwise. A double backing that copies here would lose the kind for good (`KEEP_WIDE`),
/// so every dense store takes this path, not only the one that replaces a present element.
#[inline(always)]
pub fn set_dense_element(
    elements: &mut crate::heap::ArrayElements,
    arena: &mut crate::heap::ElementArena,
    index: usize,
    value: Value,
) {
    if !elements.replace_in_place(arena, index, value) {
        mutable_array_elements(elements, arena).set(arena, index, value);
    }
}

impl Vm {
    pub fn get_index(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        key: Value,
    ) -> Result<Value, JsError> {
        if p.key_rule == crate::bytecode::KeyRule::TypedValue {
            if let Some(value) = self.dense_array_element(object, key) {
                return Ok(value);
            }
            return self.get_index_slow(p, object, key);
        }
        if let Some(index) = self.array_index_key_for(key, p.key_rule)
            && let Some(read) = self.indexed_element_get(p, object, key, index as usize)
        {
            return read;
        }
        // A symbol or an existing non-index name that the plain chain walk answers, as the
        // lane reads it (`plain_keyed_get`): no guest code runs before the slow path would.
        if let Some(value) = self.plain_keyed_get(object, key) {
            return Ok(value);
        }
        self.get_index_slow(p, object, key)
    }

    #[inline(never)]
    pub(super) fn set_index(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        key: Value,
        value: Value,
    ) -> Result<(), JsError> {
        self.set_index_mode(p, object, key, value, false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_host::TestHost;

    #[test]
    fn high_array_index_stays_out_of_dense_storage() {
        let mut vm = Vm::new(TestHost::default());
        let array = vm.heap.alloc_new_array(
            Vm::empty_object(Value::NULL),
            vec![],
        );
        assert!(vm.set_array_element(array, 1_000_000, Value::TRUE));
        let elements = vm.heap.array_elements(array).expect("dense array");
        let elements = elements.values_cow(vm.heap.element_arena());
        assert!(elements.is_empty());
        assert_eq!(vm.heap.sparse_length(array), Some(1_000_001));
    }

    #[test]
    fn bounded_holey_array_length_uses_dense_storage() {
        let program = crate::Engine::specialize("", "dense-array-holes.js").unwrap();
        let mut vm = Vm::new(TestHost::default());
        let array = vm.array_create(&program, 16_900).unwrap();

        let elements = vm.heap.array_elements(array).expect("dense array");
        let elements = elements.values_cow(vm.heap.element_arena());
        assert_eq!(elements.len(), 16_900);
        assert!(elements.iter().all(|value| value.is_deleted()));
        assert_eq!(vm.heap.sparse_length(array), None);

        assert!(vm.set_array_element(array, 16_899, Value::TRUE));
        let elements = vm.heap.array_elements(array).expect("dense array");
        let elements = elements.values_cow(vm.heap.element_arena());
        assert_eq!(elements[16_899], Value::TRUE);
        assert!(elements[16_898].is_deleted());
        assert_eq!(vm.heap.sparse_length(array), None);
    }

    #[test]
    fn bounded_sparse_write_promotes_to_dense_storage() {
        let mut vm = Vm::new(TestHost::default());
        let array = vm.heap.alloc_new_array(
            Vm::empty_object(Value::NULL),
            Vec::new(),
        );

        assert!(vm.set_array_element(array, 2_048, Value::TRUE));

        let elements = vm.heap.array_elements(array).expect("dense array");
        let elements = elements.values_cow(vm.heap.element_arena());
        assert_eq!(elements.len(), 2_049);
        assert!(elements[..2_048].iter().all(|value| value.is_deleted()));
        assert_eq!(elements[2_048], Value::TRUE);
        assert_eq!(vm.heap.sparse_length(array), None);
    }

    #[test]
    fn shrinking_large_sparse_array_promotes_and_preserves_values() {
        let mut vm = Vm::new(TestHost::default());
        let array = vm.heap.alloc_new_array(
            Vm::empty_object(Value::NULL),
            Vec::new(),
        );
        vm.heap.sparse_set_length(array, 1_000_000);
        vm.heap.sparse_set(array, 3, Value::TRUE);
        vm.heap.sparse_set(array, 999_999, Value::FALSE);

        vm.heap.sparse_set_length(array, 16_900);

        let elements = vm.heap.array_elements(array).expect("dense array");
        let elements = elements.values_cow(vm.heap.element_arena());
        assert_eq!(elements.len(), 16_900);
        assert_eq!(elements[3], Value::TRUE);
        assert!(elements[4].is_deleted());
        assert_eq!(vm.heap.sparse_length(array), None);
    }

    #[test]
    fn ordinary_indexed_writes_do_not_intern_property_names() {
        let program = crate::Engine::specialize("", "array-index-atoms.js").unwrap();
        let mut vm = Vm::new(TestHost::default());
        let array = vm.heap.alloc_new_array(
            Vm::empty_object(Value::NULL),
            Vec::new(),
        );
        let atom_count = vm.atom.sequence.len();
        vm.heap.retain_allocations_for_test();
        let cell_count = vm.heap.occupied_cell_count_for_test();

        for index in 0..1024 {
            vm.set_index(
                &program,
                array,
                Value::integer(index),
                Value::integer(index),
            )
            .unwrap();
        }

        assert_eq!(vm.atom.sequence.len(), atom_count);
        assert!(vm.lookup_array_index_atom(1023).is_none());
        assert_eq!(vm.heap.occupied_cell_count_for_test(), cell_count);
    }

    #[test]
    fn deleting_an_uninterned_present_index_does_not_create_an_atom() {
        let mut vm = Vm::new(TestHost::default());
        let array = vm.heap.alloc_new_array(
            Vm::empty_object(Value::NULL),
            vec![Value::FALSE; 1024],
        );
        let atom_count = vm.atom.sequence.len();

        assert_eq!(vm.delete_array_index(array, 1023), Value::TRUE);

        let elements = vm.heap.array_elements(array).expect("dense array");
        let elements = elements.values_cow(vm.heap.element_arena());
        assert!(elements[1023].is_deleted());
        assert_eq!(vm.atom.sequence.len(), atom_count);
        assert!(vm.lookup_array_index_atom(1023).is_none());
    }

    #[test]
    fn array_index_atom_lookup_uses_canonical_decimal_text() {
        let mut vm = Vm::new(TestHost::default());
        for index in [0, 9, 10, 99, 100, 1023, u32::MAX as usize, usize::MAX] {
            let expected = vm.index_key_atom(index);
            assert_eq!(vm.lookup_array_index_atom(index), Some(expected));
        }
    }

    #[test]
    fn indexed_write_still_calls_an_inherited_numeric_setter() {
        let source = r#"
            var observed = -1;
            Object.defineProperty(Array.prototype, "5", {
                configurable: true,
                set: function(value) { observed = value; }
            });
            var array = [];
            array[5] = 17;
            if (observed !== 17 || Object.prototype.hasOwnProperty.call(array, "5")) {
                throw new Error("inherited numeric setter was skipped");
            }
        "#;
        let program = crate::Engine::specialize(source, "array-index-setter.js").unwrap();
        let mut vm = Vm::new(TestHost::default());
        vm.execute(&program).unwrap();
    }

    #[test]
    fn indexed_write_keeps_default_inherited_data_semantics_without_atoms() {
        let source = r#"
            var prototype = [41];
            var array = [];
            Object.setPrototypeOf(array, prototype);
            array[0] = 9;
            if (array[0] !== 9 || prototype[0] !== 41 || !array.hasOwnProperty(0)) {
                throw new Error("indexed write did not create an own element");
            }
        "#;
        let program = crate::Engine::specialize(source, "array-index-prototype-data.js").unwrap();
        let mut vm = Vm::new(TestHost::default());
        assert!(vm.lookup_array_index_atom(0).is_none());
        vm.execute(&program).unwrap();
    }

    #[test]
    fn unique_array_mutation_keeps_the_allocation() {
        let mut arena = crate::heap::ElementArena::new().unwrap();
        let mut elements = crate::heap::ArrayElements::from_slice(&mut arena, &[Value::FALSE]);
        let allocation = elements.run();
        mutable_array_elements(&mut elements, &mut arena).set(&mut arena, 0, Value::TRUE);
        assert_eq!(elements.run(), allocation);
        assert_eq!(elements.get(&arena, 0).unwrap(), Value::TRUE);
    }

    #[test]
    fn shared_array_mutation_detaches_the_template() {
        let mut arena = crate::heap::ElementArena::new().unwrap();
        let template = crate::heap::ArrayElements::from_slice(&mut arena, &[Value::FALSE]);
        let mut elements = template.retain(&mut arena);
        mutable_array_elements(&mut elements, &mut arena).set(&mut arena, 0, Value::TRUE);
        assert_eq!(template.get(&arena, 0).unwrap(), Value::FALSE);
        assert_eq!(elements.get(&arena, 0).unwrap(), Value::TRUE);
        assert_ne!(template.run(), elements.run());
    }
}
