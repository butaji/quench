//! Array builtins: splice and shift.

use super::*;

impl Vm {
    pub(in crate::vm) fn array_reverse_native(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        // The plain body (`plain_array_reverse`) first: where every element is present and
        // ordinary, the steps below reduce to reversing the backing.
        if let Some(reversed) = self.plain_array_reverse(this, &[]) {
            return Ok(reversed);
        }
        let object = self.box_object_or_type_error(p, this)?;
        let length = self.array_like_length(p, object)?;
        self.reverse_array_like(p, object, length)?;
        Ok(object)
    }

    /// The generic reverse of `object`'s `length` elements: a pair both present swaps, and a pair
    /// with one present moves that value across and deletes the other slot.
    fn reverse_array_like(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        length: usize,
    ) -> Result<(), JsError> {
        let (mut lower, mut upper) = (0, length.saturating_sub(1));
        while lower < upper {
            let lower_key = Value::number(lower as f64);
            let upper_key = Value::number(upper as f64);
            let lower_present = self.has_property(p, object, lower_key)?;
            let lower_value = lower_present
                .then(|| self.get_index(p, object, lower_key))
                .transpose()?;
            let upper_present = self.has_property(p, object, upper_key)?;
            let upper_value = upper_present
                .then(|| self.get_index(p, object, upper_key))
                .transpose()?;
            match (lower_value, upper_value) {
                (Some(lower_value), Some(upper_value)) => {
                    self.set_index_mode(p, object, lower_key, upper_value, true)?;
                    self.set_index_mode(p, object, upper_key, lower_value, true)?;
                }
                (None, Some(upper_value)) => {
                    self.set_index_mode(p, object, lower_key, upper_value, true)?;
                    self.delete_array_like_property(p, object, upper_key)?;
                }
                (Some(lower_value), None) => {
                    self.delete_array_like_property(p, object, lower_key)?;
                    self.set_index_mode(p, object, upper_key, lower_value, true)?;
                }
                (None, None) => {}
            }
            lower += 1;
            upper -= 1;
        }
        Ok(())
    }

    pub(in crate::vm) fn array_shift_native(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        let object = self.box_object_or_type_error(p, this)?;
        let length = self.array_like_length(p, object)?;
        if length == 0 {
            self.set_array_like_length(p, object, 0)?;
            return Ok(Value::UNDEFINED);
        }
        if let Some(first) = self.shift_dense(object, length) {
            return Ok(first);
        }
        let first = self.get_index(p, object, Value::number(0.0))?;
        for index in 1..length {
            let source = Value::number(index as f64);
            let destination = Value::number((index - 1) as f64);
            if self.has_property(p, object, source)? {
                let value = self.get_index(p, object, source)?;
                self.set_index_mode(p, object, destination, value, true)?;
            } else {
                self.delete_array_like_property(p, object, destination)?;
            }
        }
        self.delete_array_like_property(p, object, Value::number((length - 1) as f64))?;
        self.set_array_like_length(p, object, length - 1)?;
        Ok(first)
    }

    pub(in crate::vm) fn array_unshift_native(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let object = self.box_object_or_type_error(p, this)?;
        let length = self.array_like_length(p, object)?;
        let new_length = length
            .checked_add(args.len())
            .filter(|length| *length as f64 <= MAX_SAFE_INTEGER)
            .ok_or_else(|| self.type_error(p, "array-like length exceeds safe integer".into()))?;
        if self
            .splice_dense_elements(object, length, 0, 0, args)
            .is_some()
        {
            return Ok(Value::number(new_length as f64));
        }
        if !args.is_empty() {
            for index in (1..=length).rev() {
                let source = Value::number((index - 1) as f64);
                let destination = Value::number((index + args.len() - 1) as f64);
                if self.has_property(p, object, source)? {
                    let value = self.get_index(p, object, source)?;
                    self.set_index_mode(p, object, destination, value, true)?;
                } else {
                    self.delete_array_like_property(p, object, destination)?;
                }
            }
            for (index, value) in args.iter().copied().enumerate() {
                self.set_index_mode(p, object, Value::number(index as f64), value, true)?;
            }
        }
        self.set_array_like_length(p, object, new_length)?;
        Ok(Value::number(new_length as f64))
    }

    pub(in crate::vm) fn array_splice_native(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let object = self.box_object_or_type_error(p, this)?;
        let length = self.array_like_length(p, object)?;
        let (start, delete_count) = self.splice_window(p, args, length)?;
        let removed = self.array_species_create(p, object, delete_count)?;
        let items = args.get(ITEMS_START_ARGUMENT..).unwrap_or_default();
        if self.array_splice_dense(object, length, start, delete_count, items, removed) {
            return Ok(removed);
        }
        // `removed` is held only here while guest code (getters, traps) can collect.
        self.with_call_roots([removed], |vm| {
            vm.splice_copy_removed(p, object, start, delete_count, removed)?;
            vm.set_array_like_length(p, removed, delete_count)?;
            let new_length =
                vm.splice_move_tail(p, object, length, start, delete_count, items.len())?;
            for (offset, value) in items.iter().copied().enumerate() {
                vm.set_index_mode(
                    p,
                    object,
                    Value::number((start + offset) as f64),
                    value,
                    true,
                )?;
            }
            vm.set_array_like_length(p, object, new_length)?;
            Ok(removed)
        })
    }

    /// The removed elements of `splice`: each present element of the window is read and stored at
    /// its offset in `removed`.
    fn splice_copy_removed(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        start: usize,
        delete_count: usize,
        removed: Value,
    ) -> Result<(), JsError> {
        for offset in 0..delete_count {
            let source = Value::number((start + offset) as f64);
            if self.has_property(p, object, source)? {
                let value = self.get_index(p, object, source)?;
                self.create_data_property_or_throw(p, removed, offset, value)?;
            }
        }
        Ok(())
    }

    /// The tail move of `splice`: `inserted` items grow the array by shifting its tail up, or the
    /// gap closes by shifting the tail down and deleting the vacated top indices. Returns the new
    /// length.
    fn splice_move_tail(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        length: usize,
        start: usize,
        delete_count: usize,
        inserted: usize,
    ) -> Result<usize, JsError> {
        let new_length = length
            .checked_sub(delete_count)
            .and_then(|length| length.checked_add(inserted))
            .filter(|length| *length as f64 <= MAX_SAFE_INTEGER)
            .ok_or_else(|| self.type_error(p, "splice result exceeds safe integer".into()))?;
        if inserted < delete_count {
            for index in start..(length - delete_count) {
                self.move_array_like_property(p, object, index + inserted, index + delete_count)?;
            }
            for index in (new_length..length).rev() {
                self.delete_array_like_property(p, object, Value::number(index as f64))?;
            }
        } else if inserted > delete_count {
            for index in (start..(length - delete_count)).rev() {
                self.move_array_like_property(p, object, index + inserted, index + delete_count)?;
            }
        }
        Ok(new_length)
    }

    /// `splice` of a dense array (`dense_array_length`) as one vector splice, once every
    /// guest-visible step before the moves has run: its length is still the one the
    /// arguments were clamped to, each element it moves or removes is present, `removed` is
    /// another dense array holding only holes, and no prototype accessor sees a grown index.
    /// Each generic step then reads, writes or deletes an own writable data element.
    pub(super) fn array_splice_dense(
        &mut self,
        this: Value,
        length: usize,
        start: usize,
        delete_count: usize,
        items: &[Value],
        removed: Value,
    ) -> bool {
        if this == removed {
            return false;
        }
        let Some(removed_length) = self.dense_array_length(removed) else {
            return false;
        };
        let removed_holds_holes = removed_length <= delete_count
            && self
                .heap
                .array_elements(removed)
                .is_some_and(|elements| elements.iter(self.heap.element_arena()).all(|value| value.is_deleted()));
        if !removed_holds_holes {
            return false;
        }
        let Some(taken) = self.splice_dense_elements(this, length, start, delete_count, items)
        else {
            return false;
        };
        let Some(removed_object) = self.heap.array_mut(removed) else {
            unreachable!("matched an array above");
        };
        *removed_object.elements_mut(self.heap.extras_arena(), self.heap.element_arena()) = taken.into();
        true
    }

    /// The receiver's half of `array_splice_dense`, which `unshift` also is, as
    /// `splice(0, 0, ...items)`: `this` is still a dense array of `length`
    /// (`dense_array_length`), each element from `start` on is present, and each index it
    /// grows into stores plainly, so every generic step reads, writes or deletes an own
    /// writable data element. The elements it removed, or `None` with nothing changed.
    pub(super) fn splice_dense_elements(
        &mut self,
        this: Value,
        length: usize,
        start: usize,
        delete_count: usize,
        items: &[Value],
    ) -> Option<Vec<Value>> {
        if self.dense_array_length(this) != Some(length) {
            return None;
        }
        let moved_present = self
            .heap
            .array_elements(this)
            .is_some_and(|elements| self.holes_unobserved(this, &elements.values_cow(self.heap.element_arena())[start..]));
        let new_length = (length - delete_count)
            .checked_add(items.len())
            .filter(|length| *length <= MAX_ARRAY_LENGTH)?;
        if !moved_present || !self.array_indices_store_plainly(this, length..new_length) {
            return None;
        }
        let Some(object) = self.heap.array_mut(this) else {
            unreachable!("matched an array above");
        };
        let elements = super::super::index::mutable_array_elements(object.elements_mut(self.heap.extras_arena(), self.heap.element_arena(), self.heap.extras_arena(), self.heap.element_arena()));
        let taken = elements[start..start + delete_count].to_vec();
        elements.splice(self.heap.element_arena(), start..start + delete_count, items);
        Some(taken)
    }

    /// `splice`'s start and delete count over an array-like of `length`: its first two
    /// arguments as relative index and clamped count, which convert Numbers without
    /// observing anything.
    pub(super) fn splice_window(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
        length: usize,
    ) -> Result<(usize, usize), JsError> {
        let start = args
            .first()
            .copied()
            .map(|value| self.coerce_relative_index(p, value, length))
            .transpose()?
            .unwrap_or(0);
        let available = length - start;
        let delete_count = match args.get(1).copied() {
            None if args.len() == 1 => available,
            None => 0,
            Some(value) => {
                let number = self.to_number(p, value)?;
                if number.is_nan() || number <= 0.0 {
                    0
                } else if number.is_infinite() {
                    available
                } else {
                    (number.trunc() as usize).min(available)
                }
            }
        };
        Ok((start, delete_count))
    }

    /// `splice` of this realm (`callee`) on a dense array whose steps run no guest code:
    /// Number window arguments (`splice_window`), an ArraySpeciesCreate that reads plain
    /// data to the intrinsic `%Array%` (`array_species_is_intrinsic`) and so makes a fresh
    /// array, and the dense splice (`array_splice_dense`). `None` leaves the call, with
    /// nothing observable done, to the general path.
    pub fn plain_array_splice(
        &mut self,
        p: &ResidualProgram,
        callee: Value,
        this: Value,
        args: &[Value],
    ) -> Option<Value> {
        if !self.is_current_realm_native(callee, Native::ArraySplice)
            || args
                .iter()
                .take(SPLICE_WINDOW_ARGUMENTS)
                .any(|value| value.as_number().is_none())
            || !self.array_species_is_intrinsic(this)
        {
            return None;
        }
        let length = self.dense_array_length(this)?;
        let (start, delete_count) = self.splice_window(p, args, length).ok()?;
        let removed = self.array_create(p, delete_count).ok()?;
        let items = args.get(ITEMS_START_ARGUMENT..).unwrap_or_default();
        self.array_splice_dense(this, length, start, delete_count, items, removed)
            .then_some(removed)
    }

    /// `unshift` of a dense array as `splice_dense_elements` makes it, which observes
    /// nothing; `None` leaves the general path's steps.
    pub fn plain_array_unshift(&mut self, this: Value, items: &[Value]) -> Option<Value> {
        let length = self.dense_array_length(this)?;
        self.splice_dense_elements(this, length, 0, 0, items)?;
        Some(Value::number((length + items.len()) as f64))
    }
}
