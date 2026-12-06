//! TypedArray builtins: bulk operations.

use super::*;

impl Vm {
    pub(super) fn typed_array_fill_native(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
        length: usize,
    ) -> Result<Value, JsError> {
        let source = self.core.heap.root(this);
        let value = self
            .heap
            .root(args.first().copied().unwrap_or(Value::UNDEFINED));
        let start = args.get(1).map(|value| self.core.heap.root(*value));
        let end = args
            .get(END_ARGUMENT_INDEX)
            .filter(|value| !value.is_undefined())
            .map(|value| self.core.heap.root(*value));
        let outcome = self.fill_typed_array_outcome(p, source, value, start, end, length);
        self.release_optional_roots([Some(source), Some(value), start, end]);
        outcome
    }

    /// Releases each root of `roots` that is present (`Heap::release_root`).
    fn release_optional_roots<const N: usize>(&mut self, roots: [Option<RootId>; N]) {
        for root in roots.into_iter().flatten() {
            self.core.heap.release_root(root);
        }
    }

    /// The writes of `fill` once its arguments are rooted: converts the value, then fills the range.
    fn fill_typed_array_outcome(
        &mut self,
        p: &ResidualProgram,
        source: RootId,
        value: RootId,
        start: Option<RootId>,
        end: Option<RootId>,
        length: usize,
    ) -> Result<Value, JsError> {
        let this = self.core.heap.root_value(source).unwrap();
        let kind = self.typed_array_kind(this).unwrap();
        let value = self.core.heap.root_value(value).unwrap();
        let value = self.typed_array_convert_value(p, kind, value)?;
        let start = start.and_then(|root| self.core.heap.root_value(root));
        let start = self.typed_array_relative_index(p, start.as_ref(), length)?;
        let end = match end {
            Some(root) => {
                let end = self.core.heap.root_value(root).unwrap();
                self.typed_array_relative_index(p, Some(&end), length)?
            }
            None => length,
        };
        let this = self.core.heap.root_value(source).unwrap();
        self.typed_array_validate_current_write(p, this)?;
        let end = end.min(self.typed_array_length(this).unwrap_or_default());
        if !self.typed_array_fill_elements(this, start, end, &value) {
            for index in start..end {
                self.typed_array_write_element(this, index, &value);
            }
        }
        Ok(this)
    }

    pub(super) fn typed_array_set_native(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let Some(Cell::TypedArray { buffer, .. }) = self.core.heap.get(this) else {
            return Err(self.type_error(p, "typed array receiver is invalid".into()));
        };
        // The immutable-buffer proposal rejects writes before argument effects.
        if matches!(
            self.core.heap.get(*buffer),
            Some(Cell::ArrayBuffer {
                immutable: true,
                ..
            })
        ) {
            return Err(self.type_error(p, "typed array backing buffer is immutable".into()));
        }
        let source_root = self
            .heap
            .root(args.first().copied().unwrap_or(Value::UNDEFINED));
        let target_root = self.core.heap.root(this);
        let offset_root = args.get(1).map(|value| self.core.heap.root(*value));
        let mut object_root = None;
        let outcome = self.set_typed_array_outcome(
            p,
            target_root,
            source_root,
            offset_root,
            &mut object_root,
        );
        self.release_optional_roots([
            Some(target_root),
            Some(source_root),
            offset_root,
            object_root,
        ]);
        outcome
    }

    /// The offset of a `set` as a whole number: NaN is 0, and a negative offset is a RangeError.
    fn set_start_offset(
        &mut self,
        p: &ResidualProgram,
        offset_root: Option<RootId>,
    ) -> Result<f64, JsError> {
        let start = offset_root
            .and_then(|root| self.core.heap.root_value(root))
            .map(|value| self.to_number(p, value))
            .transpose()?
            .unwrap_or(0.0);
        let start = if start.is_nan() { 0.0 } else { start.trunc() };
        if start < 0.0 {
            return Err(self.range_error(p, "typed array set offset is invalid".into()));
        }
        Ok(start)
    }

    /// The index a `set` copies from, once its `source_length` elements are known to fit a target of
    /// `current_length` from offset `start`.
    fn checked_set_start(
        &mut self,
        p: &ResidualProgram,
        start: f64,
        current_length: usize,
        source_length: usize,
    ) -> Result<usize, JsError> {
        if start.is_infinite() {
            return Err(self.range_error(p, "typed array set offset is invalid".into()));
        }
        let start = start as usize;
        if start > current_length || source_length > current_length - start {
            return Err(self.range_error(p, "typed array set source is too large".into()));
        }
        Ok(start)
    }

    /// The element count of a `set` source: a typed array in bounds, or an array-like object's length.
    fn set_source_length(
        &mut self,
        p: &ResidualProgram,
        source: Value,
        source_object: Value,
        typed_source: bool,
    ) -> Result<usize, JsError> {
        if typed_source {
            if self.typed_array_out_of_bounds(source) {
                return Err(self.type_error(p, "typed array source is invalid".into()));
            }
            Ok(self.typed_array_length(source).unwrap_or_default())
        } else {
            self.array_like_length(p, source_object)
        }
    }

    /// Copies the elements of the array-like object `object_root` into `target_root` from `start`.
    fn set_from_array_like(
        &mut self,
        p: &ResidualProgram,
        target_root: RootId,
        object_root: RootId,
        start: usize,
        source_length: usize,
    ) -> Result<(), JsError> {
        for index in 0..source_length {
            let source_object = self.core.heap.root_value(object_root).unwrap();
            let value = self.get_index(p, source_object, Value::number(index as f64))?;
            let this = self.core.heap.root_value(target_root).unwrap();
            self.typed_array_set(p, this, start + index, value)?;
        }
        Ok(())
    }

    /// The writes of `set` once its arguments are rooted: a typed array or array-like copied in at
    /// `offset`. `object_root` receives the rooted source object.
    fn set_typed_array_outcome(
        &mut self,
        p: &ResidualProgram,
        target_root: RootId,
        source_root: RootId,
        offset_root: Option<RootId>,
        object_root: &mut Option<RootId>,
    ) -> Result<Value, JsError> {
        let start = self.set_start_offset(p, offset_root)?;
        let this = self.core.heap.root_value(target_root).unwrap();
        self.typed_array_validate_current_write(p, this)?;
        let current_length = self.typed_array_length(this).unwrap_or_default();
        let source = self.core.heap.root_value(source_root).unwrap();
        let typed_source = matches!(self.core.heap.get(source), Some(Cell::TypedArray { .. }));
        let source_object = if typed_source {
            source
        } else {
            self.box_object_or_type_error(p, source)?
        };
        *object_root = Some(self.core.heap.root(source_object));
        let source_length = self.set_source_length(p, source, source_object, typed_source)?;
        let start = self.checked_set_start(p, start, current_length, source_length)?;
        if typed_source {
            self.typed_array_copy_elements(p, source, this, start, source_length)?;
        } else {
            self.set_from_array_like(
                p,
                target_root,
                (*object_root).unwrap(),
                start,
                source_length,
            )?;
        }
        Ok(Value::UNDEFINED)
    }

    pub(super) fn typed_array_validate_current_write(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<(), JsError> {
        let Some(Cell::TypedArray { buffer, .. }) = self.core.heap.get(this) else {
            return Err(self.type_error(p, "typed array receiver is invalid".into()));
        };
        let buffer = *buffer;
        if self.typed_array_out_of_bounds(this)
            || self.array_buffer_detached(buffer)
            || matches!(
                self.core.heap.get(buffer),
                Some(Cell::ArrayBuffer {
                    immutable: true,
                    ..
                })
            )
        {
            return Err(self.type_error(p, "typed array receiver is invalid".into()));
        }
        Ok(())
    }

    pub(super) fn typed_array_subarray_native(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let Some(Cell::TypedArray {
            buffer,
            object,
            length: view_length,
            ..
        }) = self.core.heap.get(this)
        else {
            return Err(self.type_error(p, "typed array receiver is invalid".into()));
        };
        let (buffer, offset, length_tracking, kind) = (
            *buffer,
            object.offset,
            view_length.is_tracking(),
            object.native.kind(),
        );
        let length = self.typed_array_length(this).unwrap_or_default();
        let begin = self.typed_array_relative_index(p, args.first(), length)?;
        let end_arg = args.get(1).filter(|value| !value.is_undefined());
        let end = match end_arg {
            Some(value) => self.typed_array_relative_index(p, Some(value), length)?,
            None => length,
        };
        let target_length = end.saturating_sub(begin);
        let target_offset = offset.saturating_add(begin.saturating_mul(kind.width()));
        let mut constructor_args = vec![buffer, Value::number(target_offset as f64)];
        let length_tracks = length_tracking && end_arg.is_none();
        if !length_tracks {
            constructor_args.push(Value::number(target_length as f64));
        }
        self.typed_array_species_create_with_args(p, this, &constructor_args, target_length)
    }
}
