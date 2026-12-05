//! TypedArray builtins: sorting.

use super::*;

impl Vm {
    pub(in crate::vm) fn typed_array_sort_native(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let comparator = args.first().copied().filter(|value| !value.is_undefined());
        if let Some(value) = comparator
            && !self.is_function(value)
        {
            return Err(self.type_error(p, "sort comparator is not callable".into()));
        }
        let Some(Cell::TypedArray { buffer, .. }) = self.heap.get(this) else {
            return Err(self.type_error(p, "typed array receiver is invalid".into()));
        };
        let buffer = *buffer;
        let immutable = matches!(
            self.heap.get(buffer),
            Some(Cell::ArrayBuffer {
                immutable: true,
                ..
            })
        );
        if self.typed_array_out_of_bounds(this) || self.array_buffer_detached(buffer) || immutable {
            return Err(self.type_error(p, "typed array receiver is invalid".into()));
        }

        let source = self.heap.root(this);
        let comparator = comparator.map(|value| self.heap.root(value));
        let mut values = Vec::new();
        let outcome = self.sort_typed_array_outcome(p, source, comparator, &mut values);
        for value in values {
            self.heap.release_root(value);
        }
        if let Some(root) = comparator {
            self.heap.release_root(root);
        }
        self.heap.release_root(source);
        outcome
    }

    /// Copies the rooted array's elements into `values`, sorts them, and writes them back.
    fn sort_typed_array_outcome(
        &mut self,
        p: &ResidualProgram,
        source: RootId,
        comparator: Option<RootId>,
        values: &mut Vec<RootId>,
    ) -> Result<Value, JsError> {
        let this = self.heap.root_value(source).unwrap();
        let length = self.typed_array_length(this).unwrap_or_default();
        for index in 0..length {
            let this = self.heap.root_value(source).unwrap();
            let value = self
                .typed_array_get(this, index)
                .unwrap_or(Value::UNDEFINED);
            values.push(self.heap.root(value));
        }
        self.typed_array_sort_values(p, values, comparator)?;
        for (index, value) in values.iter().enumerate() {
            let this = self.heap.root_value(source).unwrap();
            let value = self.heap.root_value(*value).unwrap();
            self.typed_array_set(p, this, index, value)?;
        }
        Ok(self.heap.root_value(source).unwrap())
    }

    pub(super) fn typed_array_sort_values(
        &mut self,
        p: &ResidualProgram,
        values: &mut [RootId],
        comparator: Option<RootId>,
    ) -> Result<(), JsError> {
        let Some(comparator) = comparator else {
            return super::super::sort::try_stable_sort_by(values, |left, right| {
                let left = self.heap.root_value(*left).unwrap();
                let right = self.heap.root_value(*right).unwrap();
                Ok(self.typed_array_sort_compare(left, right))
            });
        };
        let comparator = self.heap.root_value(comparator).unwrap();
        self.with_prepared_callback(comparator, Value::UNDEFINED, |vm, prepared| {
            super::super::sort::try_stable_sort_by(values, |left, right| {
                let left = vm.heap.root_value(*left).unwrap();
                let right = vm.heap.root_value(*right).unwrap();
                vm.compare_sort_callback(p, prepared, left, right)
            })
        })
    }

    pub(super) fn typed_array_sort_compare(&self, left: Value, right: Value) -> std::cmp::Ordering {
        use std::cmp::Ordering;
        if let (Some(Cell::BigInt(left)), Some(Cell::BigInt(right))) =
            (self.heap.get(left), self.heap.get(right))
        {
            return left.cmp(right);
        }
        let left = left.as_number().unwrap_or(f64::NAN);
        let right = right.as_number().unwrap_or(f64::NAN);
        if left.is_nan() {
            if right.is_nan() {
                Ordering::Equal
            } else {
                Ordering::Greater
            }
        } else if right.is_nan() {
            Ordering::Less
        } else if left == 0.0 && right == 0.0 {
            match (left.is_sign_negative(), right.is_sign_negative()) {
                (true, false) => Ordering::Less,
                (false, true) => Ordering::Greater,
                _ => Ordering::Equal,
            }
        } else {
            left.partial_cmp(&right).unwrap_or(Ordering::Equal)
        }
    }
}

impl Vm {
    /// Releases the roots a sorted copy held: its target, its sorted elements, its comparator and its source.
    pub(super) fn release_sorted_copy_roots(
        &mut self,
        source: RootId,
        comparator: Option<RootId>,
        target: Option<RootId>,
        values: Vec<RootId>,
    ) {
        if let Some(target) = target {
            self.heap.release_root(target);
        }
        for value in values {
            self.heap.release_root(value);
        }
        if let Some(root) = comparator {
            self.heap.release_root(root);
        }
        self.heap.release_root(source);
    }
}
