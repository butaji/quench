use crate::Value;
use smallvec::SmallVec;

/// Argument values a call's list holds inline before it spills to the heap: the one capacity
/// every gathered, applied, spread, Wasm and frame call list takes.
pub const INLINE_ARGUMENTS: usize = 8;

pub struct CallArguments {
    values: SmallVec<[Value; INLINE_ARGUMENTS]>,
}

impl CallArguments {
    pub(super) fn from_values<I>(values: I) -> Self
    where
        I: IntoIterator<Item = Value>,
    {
        let mut arguments = SmallVec::new();
        arguments.extend(values);
        Self { values: arguments }
    }

    /// A copy of `values`: one in place, by a loop of word copies, where they fit the inline
    /// capacity (a call's usual count), else the vector's.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn from_slice(values: &[Value]) -> Self {
        if values.len() > INLINE_ARGUMENTS {
            return Self::spilled(values);
        }
        let mut buffer = [Value::UNDEFINED; INLINE_ARGUMENTS];
        for (slot, value) in buffer.iter_mut().zip(values) {
            *slot = *value;
        }
        Self {
            values: SmallVec::from_buf_and_len(buffer, values.len()),
        }
    }

    #[cold]
    #[inline(never)]
    fn spilled(values: &[Value]) -> Self {
        Self {
            values: SmallVec::from_slice(values),
        }
    }

    #[inline]
    pub fn as_slice(&self) -> &[Value] {
        &self.values
    }
}
