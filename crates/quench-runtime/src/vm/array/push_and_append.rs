//! Array builtins: push and append.

use super::*;

impl Vm {
    pub(in crate::vm) fn array_push_native(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        if let Some(length) = self.array_push_dense(this, args) {
            return Ok(length);
        }
        self.array_push_with_array_like_semantics(p, this, args)
    }

    /// CreateDataPropertyOrThrow of `values` at indices `start..` of `array`, a dense array
    /// (`dense_array_length`) of length `start`: each definition appends a plain element,
    /// whatever its prototypes hold, as a definition consults none. `false` leaves `array`
    /// untouched.
    pub(in crate::vm) fn append_dense_definitions(
        &mut self,
        array: Value,
        start: usize,
        values: &[Value],
    ) -> bool {
        if self.dense_array_length(array) != Some(start)
            || start
                .checked_add(values.len())
                .is_none_or(|end| end > MAX_ARRAY_LENGTH)
        {
            return false;
        }
        if self
            .heap
            .grow_array_elements(array, |elements, arena| elements.extend_from_slice(arena, values))
            .is_none()
        {
            unreachable!("matched an array above");
        }
        true
    }

    /// `push(value)` onto a direct array whose ordinary push is proved (`ordinary_push_proved`):
    /// OrdinarySet of the index at its length defines a plain element there, and `length` grows
    /// by one, so the steps are one append: in the backing's room by the staged row
    /// (`push_in_room`), else through the heap, which copies a shared backing and logs a store
    /// the write barrier needs. `None` leaves any other call to `array_push_dense`.
    #[inline(always)]
    pub(in crate::vm) fn array_push_one(&mut self, this: Value, value: Value) -> Option<Value> {
        let object = self.heap.record_array(this)?;
        let elements = object.elements_if_backed(self.heap.extras_arena())?;
        let length = elements.len(self.heap.element_arena());
        let room = elements.capacity(self.heap.element_arena());
        if length >= MAX_ARRAY_LENGTH || !self.ordinary_push_proved(this) {
            return None;
        }
        match self.push_in_room(this, value, room) {
            Some(grown) => Some(grown),
            None => self.push_by_heap(this, value, length),
        }
    }

    /// Whether the ordinary push proof covers `array`: one compare of its record ID with the
    /// held proof's (`held_ordinary_push_array`). Any other array is proved once, here, and
    /// its proof then holds until a change retires it.
    #[inline(always)]
    fn ordinary_push_proved(&self, array: Value) -> bool {
        array.direct_array_index() == Some(crate::heap::held_ordinary_push_array())
            || self.prove_ordinary_push(array)
    }

    /// `ordinary_push_proved` past the held proof: the array holds ordinary dense elements
    /// (`Object::holds_ordinary_elements`) and its prototype chain holds no index
    /// (`link_chain_holds_no_index`, whose proof a change to any prototype retires). The proof
    /// is held only once both facts are, so a change that falsifies either retires it.
    #[cold]
    #[inline(never)]
    fn prove_ordinary_push(&self, array: Value) -> bool {
        let Some(object) = self.heap.record_array(array) else {
            return false;
        };
        if !object.holds_ordinary_elements(self.heap.extras_arena())
            || !self.link_chain_holds_no_index(object.proto_link())
        {
            return false;
        }
        if let Some(id) = array.direct_array_index() {
            crate::heap::set_ordinary_push_array(id);
        }
        true
    }

    /// `chain_holds_no_index` of the prototype `link` names, matched undecoded against the
    /// held proof's links.
    #[inline(always)]
    pub(super) fn link_chain_holds_no_index(&self, link: crate::heap::ProtoLink) -> bool {
        self.heap
            .dependencies()
            .index_free_chain()
            .is_some_and(|proof| proof.links.contains(&link.bits()))
            || self.prove_index_free_chain(link.prototype())
    }

    /// The staged append (`staged::builtins::array_push_one`) of `value` to `array`, whose
    /// backing it owns alone and has `room` slots for, as a store the write barrier passes
    /// without logging. The unlogged check is the only mutable access; the append writes
    /// through the record base. A growth adds no payload then, so there is nothing to charge.
    #[inline(always)]
    pub(super) fn push_in_room(
        &mut self,
        array: Value,
        value: Value,
        room: usize,
    ) -> Option<Value> {
        let records = self.heap.array_record_base()?;
        self.heap.record_array_store_mut_unlogged(array, value)?;
        crate::staged::builtins::concrete_array_push(&self.heap, records, array, room, value)
    }

    /// `array_push_one` past the room of the backing, or of a store the write barrier logs:
    /// the heap appends (`Heap::push_array_element`), copying a shared backing and charging
    /// any growth. The new length is `length` plus one.
    #[inline(never)]
    pub(super) fn push_by_heap(
        &mut self,
        this: Value,
        value: Value,
        length: usize,
    ) -> Option<Value> {
        self.heap.push_array_element(this, value)?;
        Some(Value::length(length + 1))
    }

    /// `push` onto a dense array as one append: the single-value case is `array_push_one`,
    /// every other dense receiver `array_push_appended`. The one core of `Array.prototype.push`,
    /// called by the general native and the steady call path alike.
    #[inline(always)]
    pub fn array_push_dense(&mut self, this: Value, args: &[Value]) -> Option<Value> {
        if let [value] = *args
            && let Some(length) = self.array_push_one(this, value)
        {
            return Some(length);
        }
        self.array_push_appended(this, args)
    }

    /// `push` onto a dense array (`dense_array_length`) as one append, when each appended
    /// index stores plainly (`array_indices_store_plainly`).
    pub(super) fn array_push_appended(&mut self, this: Value, args: &[Value]) -> Option<Value> {
        let length = self.dense_array_length(this)?;
        let final_length = length.checked_add(args.len())?;
        if final_length > MAX_ARRAY_LENGTH {
            return None;
        }
        if !self.array_indices_store_plainly(this, length..final_length) {
            return None;
        }
        if self
            .heap
            .grow_array_elements(this, |elements, arena| elements.extend_from_slice(arena, args))
            .is_none()
        {
            unreachable!("matched an array above");
        }
        Some(Value::number(final_length as f64))
    }

    /// `array[length] = value` on a dense array (`dense_array_length`) as one append, when
    /// no prototype claims the index (`inherited_index_unclaimed`).
    pub(in crate::vm) fn append_dense_element(
        &mut self,
        this: Value,
        index: usize,
        value: Value,
    ) -> bool {
        let Some(array) = self.heap.array(this) else {
            return false;
        };
        let one_based = array.is_one_based(self.heap.extras_arena(), self.heap.element_arena());
        let Some(slot) = index.checked_sub(usize::from(one_based)) else {
            return false;
        };
        if (one_based && value.is_undefined())
            || self.dense_array_length(this) != Some(slot)
            || index >= MAX_ARRAY_LENGTH
            || !self.inherited_index_unclaimed(this, index)
        {
            return false;
        }
        self.append_at_dense_slot(this, slot, value)
    }

    fn append_at_dense_slot(&mut self, this: Value, slot: usize, value: Value) -> bool {
        if self.heap.array(this).is_some_and(|a| a.is_inline_elements())
            && slot < crate::staged::object_encoding::INLINE_PROPERTY_COUNT
            && let Some(object) = self.heap.array_store_mut(this, value)
            && object.try_store_inline(slot, value)
        {
            return true;
        }
        if self.heap.push_double_element(this, value) {
            return true;
        }
        if self
            .heap
            .grow_array_elements(this, |elements, arena| elements.push(arena, value))
            .is_none()
        {
            unreachable!("matched an array above");
        }
        true
    }

    /// `define_array_literal_element` into a literal's dense storage: the hole `MakeArray`
    /// left at `index` (`Vm::hole_array`), or the next element at the literal's length. A
    /// literal is unreachable from guest code until it is complete, so no prototype observes
    /// the index, and CreateDataProperty stores the value as its own element. `false` leaves
    /// any other definition to `define_array_literal_element`.
    pub fn define_literal_element(&mut self, array: Value, index: usize, value: Value) -> bool {
        if index >= MAX_ARRAY_LENGTH {
            return false;
        }
        let one_based = self.heap.array(array).is_some_and(|object| object.is_one_based(self.heap.extras_arena(), self.heap.element_arena()));
        let stored = if one_based && value.is_undefined() { Value::DELETED } else { value };
        if let Some(done) = self.try_define_inline_literal(array, index, stored) {
            return done;
        }
        let Some(length) = self.dense_array_length(array) else {
            return false;
        };
        if index > length {
            return self.try_define_one_based_gap(array, one_based, index, stored);
        }
        self.write_literal_dense_slot(array, index, length, stored)
    }

    fn try_define_inline_literal(&mut self, array: Value, index: usize, stored: Value) -> Option<bool> {
        let object = self.heap.array(array)?;
        if !object.is_inline_elements() {
            return None;
        }
        if let Some(object) = self.heap.array_store_mut(array, stored)
            && object.try_store_inline(index, stored)
        {
            return Some(true);
        }
        if self.heap.array_mut(array).is_none() {
            return Some(false);
        }
        self.heap.materialize_inline_array_elements(array);
        None
    }

    fn try_define_one_based_gap(
        &mut self,
        array: Value,
        one_based: bool,
        index: usize,
        stored: Value,
    ) -> bool {
        one_based
            && index <= crate::staged::object_encoding::INLINE_PROPERTY_COUNT
            && self
                .heap
                .grow_array_elements(array, |elements, arena| {
                    while elements.len(arena) < index {
                        elements.push(arena, Value::DELETED);
                    }
                    elements.push(arena, stored);
                })
                .is_some()
    }

    fn write_literal_dense_slot(
        &mut self,
        array: Value,
        index: usize,
        length: usize,
        stored: Value,
    ) -> bool {
        let Some(edge) = self.heap.object_store_mutation(array, stored) else {
            return false;
        };
        if index < length {
            // In place where the backing takes it: a literal starts as `hole_array`'s double
            // holes, which a copy would widen for good (`set_dense_element`).
            let (elements, arena) = edge.into_elements();
            super::super::index::set_dense_element(elements, arena, index, stored);
            return true;
        }
        self.heap.push_double_element(array, stored)
            || self
                .heap
                .grow_array_elements(array, |elements, arena| elements.push(arena, stored))
                .is_some()
    }

    /// ArrayAccumulation's CreateDataPropertyOrThrow of `values` at a dense literal's next
    /// indices (`define_literal_element` of each at the literal's length) as one append.
    /// `false` leaves the literal untouched.
    pub(in crate::vm) fn append_literal_elements(
        &mut self,
        array: Value,
        values: &[Value],
    ) -> bool {
        let Some(length) = self.dense_array_length(array) else {
            return false;
        };
        if length
            .checked_add(values.len())
            .is_none_or(|end| end > MAX_ARRAY_LENGTH)
        {
            return false;
        }
        if self
            .heap
            .grow_array_elements(array, |elements, arena| elements.extend_from_slice(arena, values))
            .is_none()
        {
            unreachable!("matched an array above");
        }
        true
    }

    pub(super) fn array_push_with_array_like_semantics(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let object = self.box_object_or_type_error(p, this)?;
        let length = self.array_like_length(p, object)?;
        let final_length = length
            .checked_add(args.len())
            .filter(|length| *length as f64 <= MAX_SAFE_INTEGER)
            .ok_or_else(|| self.type_error(p, "array-like length exceeds safe integer".into()))?;
        for (offset, value) in args.iter().copied().enumerate() {
            self.set_index_mode(
                p,
                object,
                Value::number((length + offset) as f64),
                value,
                true,
            )?;
        }
        self.set_array_like_length(p, object, final_length)?;
        Ok(Value::number(final_length as f64))
    }
}
