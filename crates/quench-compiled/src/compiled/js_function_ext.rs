//! The JS function's compiled-tier extension: the entry it installs and the calls it makes.

use super::*;

#[quench_macros::ext(CompiledJsFunctionOps1)]
impl CompiledJsFunction {

    pub fn params(&self) -> usize {
        self.params
    }

    /// The numeric body's result on `arguments`; `None` for too few arguments, an argument
    /// that is no Number, or an interrupted run.
    pub fn call(
        &self,
        arguments: &[Value],
        interrupt: &quench_runtime::ExecutionInterrupt,
        poll_page: Option<(usize, usize)>,
    ) -> Option<Value> {
        let arguments = arguments.get(..self.params)?;
        let BodyReturn { status, value } =
            run_numeric_entry(self.entry, arguments.as_ptr().cast(), interrupt, poll_page);
        #[cfg(feature = "test-support")]
        self.native_entries
            .set(self.native_entries.get().saturating_add(1));
        (status == 0).then_some(())?;
        Some(match self.result {
            NativeNumberResult::Int32 => Value::integer(value as u32 as i32),
            NativeNumberResult::Float64 => Value::number(f64::from_bits(value)),
        })
    }

    #[cfg(all(feature = "test-support", not(quench_profiled)))]
    pub fn native_entries(&self) -> u64 {
        self.native_entries.get()
    }
}
