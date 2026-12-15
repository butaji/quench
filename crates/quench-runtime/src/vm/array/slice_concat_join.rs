//! Array builtins: slice concat join.

use super::*;

impl Vm {
    /// Array.prototype.concat: the dense body (`array_concat_dense`) first, on the boxed receiver,
    /// which answers when no step can be observed; otherwise the general steps, which read each
    /// item's `@@isConcatSpreadable` (`concat_item_spreadable`) and length and copy its elements
    /// through `copy_present_range`.
    pub(in crate::vm) fn array_concat_native(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let source = self.box_object_or_type_error(p, this)?;
        // The dense prefix, unless the dispatcher just ran it and it declined (`fast_declined`).
        if self.call.declined_fast.take() != Some(Native::ArrayConcat)
            && let Some(result) = self.array_concat_dense(source, args)
        {
            return Ok(result);
        }
        let target = self.array_species_create(p, source, 0)?;
        // `target` is held only here while guest code (getters, traps) can collect.
        self.with_call_roots([target], |vm| {
            let next = vm.concat_items_into(p, target, source, args)?;
            vm.set_array_like_length(p, target, next)?;
            Ok(target)
        })
    }

    /// Appends `source` and then each of `args` to `target`: a spreadable item contributes its
    /// array-like range, any other item one element. Returns the next free index.
    fn concat_items_into(
        &mut self,
        p: &ResidualProgram,
        target: Value,
        source: Value,
        args: &[Value],
    ) -> Result<usize, JsError> {
        let spreadable_atom = self
            .well_known_symbols
            .get(WellKnownSymbol::IsConcatSpreadable)
            .ok_or_else(|| JsError("Symbol.isConcatSpreadable is not initialized".into()))?;
        let mut next = 0usize;
        for item in std::iter::once(source).chain(args.iter().copied()) {
            if !self.concat_item_spreadable(p, item, spreadable_atom)? {
                if next as f64 >= MAX_SAFE_INTEGER {
                    return Err(
                        self.expected_error(p, Expected::ArrayConcatIndexExceedsSafeInteger)
                    );
                }
                self.create_data_property_or_throw(p, target, next, item)?;
                next += 1;
                continue;
            }
            let length = self.array_like_length(p, item)?;
            if next.saturating_add(length) as f64 > MAX_SAFE_INTEGER {
                return Err(self.expected_error(p, Expected::ArrayConcatLengthExceedsSafeInteger));
            }
            self.copy_present_range(p, target, next, item, 0..length)?;
            next += length;
        }
        Ok(next)
    }

    /// The dense body of Array.prototype.slice (`plain_array_slice`), unless the call's fast path was declined.
    fn dense_array_slice(&mut self, this: Value, args: &[Value]) -> Option<Value> {
        if self.call.declined_fast.take() == Some(Native::ArraySlice) {
            return None;
        }
        let proof = self.prove_dense(this)?;
        self.plain_array_slice(proof, args)
    }

    /// Array.prototype.slice: the dense body (`plain_array_slice`) first, which answers an array
    /// of this realm's ArrayCreate whose range is present own data elements, with immediate
    /// bounds; otherwise the general steps (ArraySpeciesCreate, [[Get]] per index).
    pub(in crate::vm) fn array_slice_native(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        if let Some(sliced) = self.dense_array_slice(this, args) {
            return Ok(sliced);
        }
        let object = self.box_object_or_type_error(p, this)?;
        let length = self.array_like_length(p, object)?;
        let start = args
            .first()
            .copied()
            .filter(|value| !value.is_undefined())
            .map(|value| self.coerce_relative_index(p, value, length))
            .transpose()?
            .unwrap_or(0);
        let end = args
            .get(1)
            .copied()
            .filter(|value| !value.is_undefined())
            .map(|value| self.coerce_relative_index(p, value, length))
            .transpose()?
            .unwrap_or(length);
        let count = end.saturating_sub(start);
        let result = self.array_species_create(p, object, count)?;
        // `result` is held only here while guest code (getters, traps) can collect.
        self.with_call_roots([result], |vm| {
            vm.copy_present_range(p, result, 0, object, start..start + count)?;
            vm.set_array_like_length(p, result, count)?;
            Ok(result)
        })
    }

    /// Array.prototype.includes: the dense search (`dense_search_resume`) first, which decides a
    /// dense array from an immediate or absent `fromIndex`; otherwise the general steps, which
    /// resume the dense search at a hole a prototype may hold and read the rest by [[Get]].
    /// A dispatcher's declined walk (`fast_search_declined`) supplies its resume index instead.
    pub(in crate::vm) fn array_includes_native(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let declined = self.call.declined_fast.take() == Some(Native::ArrayIncludes);
        let recorded = self.call.declined_resume.take();
        let resume = if declined {
            recorded
        } else {
            match self.dense_search_resume(Native::ArrayIncludes, this, args) {
                Ok(found) => return Ok(found),
                Err(resume) => resume,
            }
        };
        let object = self.box_object_or_type_error(p, this)?;
        let length = self.array_like_length(p, object)?;
        if length == 0 {
            return Ok(Value::FALSE);
        }
        let search = args.first().copied().unwrap_or(Value::UNDEFINED);
        let from = match args.get(1) {
            Some(&value) => self.to_number(p, value)?,
            None => 0.0,
        };
        let start = match resume {
            Some(index) => index,
            None => match self.includes_dense_start(object, length, from, search) {
                Ok(index) => index,
                Err(answer) => return Ok(answer),
            },
        };
        self.includes_from(p, object, start, length, search)
    }

    /// The dense walk from `from`: `Err` carries the answer it decides, `Ok` the hole to resume at.
    fn includes_dense_start(
        &mut self,
        object: Value,
        length: usize,
        from: f64,
        search: Value,
    ) -> Result<usize, Value> {
        let range = crate::units::relative_index(from, length);
        match self.search_dense(object, range..length, false, search, Match::SameValueZero) {
            Search::Found(_) => Err(Value::TRUE),
            Search::Missing => Err(Value::FALSE),
            Search::Resume(index) => Ok(index),
        }
    }

    /// The general steps of `includes` from `start`: each element is read by [[Get]] and compared
    /// with SameValueZero.
    fn includes_from(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        start: usize,
        length: usize,
        search: Value,
    ) -> Result<Value, JsError> {
        for index in start..length {
            let value = self.get_index(p, object, Value::number(index as f64))?;
            if self.same_value_zero(value, search) {
                return Ok(Value::TRUE);
            }
        }
        Ok(Value::FALSE)
    }

    pub(in crate::vm) fn array_join_native(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        self.with_call_roots(std::iter::once(this).chain(args.iter().copied()), |vm| {
            let object = vm.box_object_or_type_error(p, this)?;
            vm.with_call_roots([object], |vm| {
                let length = vm.array_like_length(p, object)?;
                let separator = match args.first().copied() {
                    None | Some(Value::UNDEFINED) => JsString::from_text(","),
                    Some(value) => vm.coerce_js_string(p, value)?,
                };
                let mut output = super::super::wtf16::JsStringBuilder::default();
                // The dense prefix is the one join body (`plain_join_prefix`); the rest is the spec's.
                let (prefix, stop) = vm.plain_join_prefix(object, length, &separator);
                output.append(&prefix);
                for index in stop..length {
                    if index != 0 {
                        output.append(&separator);
                    }
                    let value = vm.get_index(p, object, Value::number(index as f64))?;
                    if value.is_null() || value.is_undefined() {
                        continue;
                    }
                    output.append(&vm.coerce_js_string(p, value)?);
                }
                let output = vm.string_build_result(p, output.finish())?;
                Ok(vm.heap.alloc_string(output))
            })
        })
    }
}
