//! indexed array builtins: index search.

use super::*;

impl Vm {
    pub(in crate::vm) fn array_last_index_of_native(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let object = self.box_object_or_type_error(p, this)?;
        let length = self.array_like_length(p, object)?;
        self.array_last_index_of_with_length(p, object, args, length)
    }

    pub(in crate::vm) fn typed_array_last_index_of_native(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let Some(Cell::TypedArray { buffer, .. }) = self.core.heap.get(this) else {
            return Err(self.type_error(p, "typed array lastIndexOf receiver is invalid".into()));
        };
        if self.typed_array_out_of_bounds(this) || self.array_buffer_detached(*buffer) {
            return Err(self.type_error(p, "typed array lastIndexOf receiver is invalid".into()));
        }
        let length = self.typed_array_length(this).unwrap_or(0);
        self.array_last_index_of_with_length(p, this, args, length)
    }

    pub(super) fn array_last_index_of_with_length(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        args: &[Value],
        length: usize,
    ) -> Result<Value, JsError> {
        if length == 0 {
            return Ok(Value::number(NOT_FOUND));
        }
        let from = match args.get(1) {
            None => length as isize - 1,
            Some(value) => {
                let number = self.to_number(p, *value)?;
                let integer = crate::units::to_integer_or_infinity(number);
                if integer < 0.0 {
                    // Past the front (even -Infinity) the cast saturates below zero.
                    (length as f64 + integer) as isize
                } else {
                    (integer as usize).min(length - 1) as isize
                }
            }
        };
        if from < 0 {
            return Ok(Value::number(NOT_FOUND));
        }
        let search = args.first().copied().unwrap_or(Value::UNDEFINED);
        self.strict_search(p, object, 0..from as usize + 1, true, search, None)
    }

    /// The index in `range` of the first element of `object` (the last when `reverse`) that
    /// strictly equals `search`, or -1: the dense view decides what it can, and HasProperty
    /// and Get the rest (`indexOf` and `lastIndexOf`). `resume` is the index a dense walk
    /// already reached (`dense_search_resume`), where the general steps begin; `None` walks the
    /// dense view over `range` first.
    pub(super) fn strict_search(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        range: std::ops::Range<usize>,
        reverse: bool,
        search: Value,
        resume: Option<usize>,
    ) -> Result<Value, JsError> {
        let first = match self.strict_search_start(object, range.clone(), reverse, search, resume) {
            Ok(first) => first,
            Err(answer) => return Ok(answer),
        };
        let remaining = if reverse {
            first + 1 - range.start
        } else {
            range.end - first
        };
        for step in 0..remaining {
            let index = if reverse { first - step } else { first + step };
            let key = Value::number(index as f64);
            if self.has_property(p, object, key)? {
                let value = self.get_index(p, object, key)?;
                if self.strict_equal(value, search) {
                    return Ok(Value::number(index as f64));
                }
            }
        }
        Ok(Value::number(NOT_FOUND))
    }

    /// Where the general steps of a strict search begin: `resume`, or where the dense walk over
    /// `range` stopped. `Err` carries the answer when the dense walk decides it.
    fn strict_search_start(
        &self,
        object: Value,
        range: std::ops::Range<usize>,
        reverse: bool,
        search: Value,
        resume: Option<usize>,
    ) -> Result<usize, Value> {
        match resume {
            Some(index) => Ok(index),
            None => match self.search_dense(object, range, reverse, search, Match::Strict) {
                Search::Found(index) => Err(Value::number(index as f64)),
                Search::Missing => Err(Value::number(NOT_FOUND)),
                Search::Resume(index) => Ok(index),
            },
        }
    }

    /// Array.prototype.indexOf: the dense search (`dense_search_resume`) first, which decides a
    /// dense array from an integer or absent `fromIndex`; otherwise the general steps
    /// (`strict_search`, which resumes the dense walk at a hole and reads the rest by [[Get]]).
    /// A dispatcher's declined walk (`fast_search_declined`) supplies its resume index instead.
    pub(in crate::vm) fn array_index_of_native(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let declined = self.job_queue.declined_fast.take() == Some(Native::ArrayIndexOf);
        let recorded = self.job_queue.declined_resume.take();
        let resume = if declined {
            recorded
        } else {
            match self.dense_search_resume(Native::ArrayIndexOf, this, args) {
                Ok(found) => return Ok(found),
                Err(resume) => resume,
            }
        };
        let object = self.box_object_or_type_error(p, this)?;
        let length = self.array_like_length(p, object)?;
        if length == 0 {
            return Ok(Value::number(NOT_FOUND));
        }
        let start = match args.get(1) {
            None => 0,
            Some(value) => {
                let number = self.to_number(p, *value)?;
                if number == f64::INFINITY {
                    return Ok(Value::number(NOT_FOUND));
                }
                crate::units::relative_index(number, length)
            }
        };
        let search = args.first().copied().unwrap_or(Value::UNDEFINED);
        self.strict_search(p, object, start..length, false, search, resume)
    }
}
