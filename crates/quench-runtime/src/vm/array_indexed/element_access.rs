//! indexed array builtins: element access.

use super::*;
use crate::vm::array_copy::CopyingNative;
use crate::staged::Strict;

impl Vm {
    #[cfg_attr(not(stencil_build), inline(never))]
    pub(in crate::vm) fn array_indexed_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            Native::ArrayAt => self.array_at_native(p, this, args),
            Native::ArrayLastIndexOf => self.array_last_index_of_native(p, this, args),
            Native::ArrayIndexOf => self.array_index_of_native(p, this, args),
            Native::ArrayCopyWithin => self.array_copy_within_native(p, this, args),
            Native::ArrayWith => self.array_copy_native(p, CopyingNative::With, this, args),
            native if native.is_array_callback() => {
                self.array_callback_native(p, native, this, args)
            }
            Native::ArrayGroup | Native::ArrayGroupToMap => {
                self.array_group_native(p, native, this, args)
            }
            Native::ArrayFlatMap => self.array_flatten_native(p, native, this, args),
            _ => unreachable!("non-indexed native routed to array index dispatch"),
        }
    }

    pub(in crate::vm) fn array_at_native(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        // The plain body (`plain_array_at`) first: an int32 index into a present element needs
        // no guest code.
        if let Some(value) = self
            .prove_dense(this)
            .and_then(|proof| self.plain_array_at(proof, args))
        {
            return Ok(value);
        }
        let object = self.box_object_or_type_error(p, this)?;
        let length = self.array_like_length(p, object)?;
        let Some(index) =
            self.indexed_at_index(p, args.first().copied().unwrap_or(Value::UNDEFINED), length)?
        else {
            return Ok(Value::UNDEFINED);
        };
        self.get_index(p, object, Value::number(index as f64))
    }

    pub(in crate::vm) fn array_copy_within_native(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let object = self.box_object_or_type_error(p, this)?;
        let length = self.array_like_length(p, object)?;
        let (target, source, count) = self.copy_within_range(p, args, length)?;
        for offset in 0..count {
            let from = if target <= source {
                source + offset
            } else {
                source + count - offset - 1
            };
            let to = if target <= source {
                target + offset
            } else {
                target + count - offset - 1
            };
            let from_key = Value::number(from as f64);
            let to_key = Value::number(to as f64);
            if self.has_property(p, object, from_key)? {
                let value = self.get_index(p, object, from_key)?;
                self.set_index_mode::<Strict>(p, object, to_key, value)?;
            } else {
                self.delete_array_like_property(p, object, to_key)?;
            }
        }
        Ok(object)
    }

    /// The target, source and element count `copyWithin` reads from its arguments: the count is
    /// clamped so that neither range leaves the array.
    fn copy_within_range(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
        length: usize,
    ) -> Result<(usize, usize, usize), JsError> {
        let target = args
            .first()
            .map(|value| self.coerce_relative_index(p, *value, length))
            .transpose()?
            .unwrap_or(0);
        let source = args
            .get(1)
            .map(|value| self.coerce_relative_index(p, *value, length))
            .transpose()?
            .unwrap_or(0);
        let end = args
            .get(END_ARGUMENT)
            .copied()
            .filter(|value| !value.is_undefined())
            .map(|value| self.coerce_relative_index(p, value, length))
            .transpose()?
            .unwrap_or(length);
        let count = end
            .saturating_sub(source)
            .min(length.saturating_sub(target));
        Ok((target, source, count))
    }

    pub fn array_like_length(
        &mut self,
        p: &ResidualProgram,
        object: Value,
    ) -> Result<usize, JsError> {
        if let Some(length) = self.own_array_length(object) {
            return Ok(length);
        }
        let length_atom = self.atom.length;
        let value = self.get_property(p, object, length_atom)?;
        let number = self.to_number(p, value)?;
        Ok(crate::units::to_length(number))
    }

    /// The first element a reducer called without an initial value visits
    /// (`ArrayIteration::advance`), skipping what HasProperty finds absent: its accumulator.
    /// `None` when every element is absent.
    pub(super) fn array_first_present(
        &mut self,
        p: &ResidualProgram,
        iteration: &mut ArrayIteration,
    ) -> Result<Option<Value>, JsError> {
        while let Some(index) = iteration.advance() {
            let key = Value::length(index);
            if iteration.typed_array || self.has_property(p, iteration.receiver, key)? {
                return self.get_index(p, iteration.receiver, key).map(Some);
            }
        }
        Ok(None)
    }
}
