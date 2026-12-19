//! Typed command-line inputs and the single host effect admitted by the JS scalar entry.

use crate::Value;

/// A value the closed executor can pass between approved rows.
#[derive(Clone, Copy)]
pub enum ScalarValue {
    Guest(Value),
    ArgumentText(u32),
    NoArgument,
    HostCall(HostCallKind),
}

/// Host operations which the closed JS entry may invoke.
#[derive(Clone, Copy)]
pub enum HostCallKind {
    Number,
    ConsoleLog,
}

/// Node-owned argv and output at the edge of the closed scalar executor.
pub trait ScalarHost {
    type Error;

    /// The string at the guest-visible argv index, or `None` when it is absent.
    fn argument(&self, index: u32) -> Option<&str>;

    /// Apply the admitted coercion. `Number` uses the shared ECMAScript StringToNumber routine.
    fn coerce(&mut self, kind: HostCallKind, value: ScalarValue) -> Result<Value, Self::Error>;

    /// Write one already-converted number as the entry's single output line.
    fn write_line(&mut self, value: Value) -> Result<(), Self::Error>;
}

/// Bare Lua CLI input and output, preserving the language's exact integer subtype.
pub trait BareScalarHost {
    type Error;

    /// The guest-visible argument string. Index zero is the script name; absent keys are nil.
    fn argument(&self, index: i64) -> Option<&str>;

    /// Parse the indexed argument with the host row's exact number grammar.
    fn parse_number(
        &mut self,
        index: i64,
        parser: &'static crate::staged::host_rows::NumberParser,
    ) -> Result<Option<crate::staged::host_rows::ParsedNumber>, Self::Error>;

    /// Print the exact Lua integer or float using the host's ordinary number formatting.
    fn write_lua_number(
        &mut self,
        value: crate::staged::host_rows::ParsedNumber,
    ) -> Result<(), Self::Error>;
}

/// ECMAScript StringToNumber shared with the VM's Number constructor.
pub fn string_to_number(text: &str) -> f64 {
    crate::vm::number::string_to_number_text(text)
}
