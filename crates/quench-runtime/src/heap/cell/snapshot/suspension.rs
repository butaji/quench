//! Snapshot tags of suspended activations: call contexts, completions and async generator requests.

use super::*;

// A suspended generator or iterator helper: its saved activation is plain data, whose program
// counter names the same instruction of the same function record once restored.
use crate::vm::activation::{
    AsyncGeneratorOperation, AsyncGeneratorRequest, CallContext, Completion,
};

snapshot_enum!(async_generator_operation: AsyncGeneratorOperation { Next, Return, Throw });
snapshot_enum!(iterator_zip_mode: IteratorZipMode { Shortest, Longest, Strict });

macro_rules! snap_via_enum {
    ($($ty:ty => $module:ident;)*) => {$(
        impl Snap for $ty {
            fn snap(&self, writer: &mut Writer) -> SnapshotResult<()> {
                $module::write(writer, *self);
                Ok(())
            }
            fn unsnap(reader: &mut Reader<'_>) -> SnapshotResult<Self> {
                $module::read(reader)
            }
        }
    )*};
}
snap_via_enum! {
    AsyncGeneratorOperation => async_generator_operation;
    IteratorZipMode => iterator_zip_mode;
}

snap_struct!(AsyncGeneratorRequest {
    operation,
    promise,
    value
});
snap_struct!(crate::vm::ActiveIterator { iterator, done });

/// `CallContext` tags, in declaration order.
mod call_context_tag {
    pub(super) const FUNCTION: u8 = 0;
    pub(super) const DIRECT_EVAL: u8 = 1;
    pub(super) const INDIRECT_EVAL: u8 = 2;
    pub(super) const INTERNAL: u8 = 3;
    pub(super) const CONSTRUCTOR: u8 = 4;
}

impl Snap for CallContext {
    fn snap(&self, writer: &mut Writer) -> SnapshotResult<()> {
        let (tag, value) = match *self {
            Self::Function(value) => (call_context_tag::FUNCTION, value),
            Self::DirectEval(value) => (call_context_tag::DIRECT_EVAL, value),
            Self::IndirectEval(value) => (call_context_tag::INDIRECT_EVAL, value),
            Self::Internal => (call_context_tag::INTERNAL, Value::UNDEFINED),
            Self::Constructor(value) => (call_context_tag::CONSTRUCTOR, value),
        };
        writer.u8(tag);
        writer.value(value);
        Ok(())
    }
    fn unsnap(reader: &mut Reader<'_>) -> SnapshotResult<Self> {
        let tag = reader.u8()?;
        let value = reader.value()?;
        Ok(match tag {
            call_context_tag::FUNCTION => Self::Function(value),
            call_context_tag::DIRECT_EVAL => Self::DirectEval(value),
            call_context_tag::INDIRECT_EVAL => Self::IndirectEval(value),
            call_context_tag::INTERNAL => Self::Internal,
            call_context_tag::CONSTRUCTOR => Self::Constructor(value),
            _ => return Err(SnapshotError("invalid snapshot call context".into())),
        })
    }
}

/// `Completion` tags, in declaration order. 2 was a thrown resume's, which no suspension
/// records (a throw enters the frame's error boundary at once); snapshots keep the numbers.
mod completion_tag {
    pub(super) const GENERATOR_START: u8 = 0;
    pub(super) const RETURN: u8 = 1;
    pub(super) const YIELD: u8 = 3;
    pub(super) const AWAIT: u8 = 4;
}

impl Snap for Completion {
    fn snap(&self, writer: &mut Writer) -> SnapshotResult<()> {
        let (tag, value) = match *self {
            Self::GeneratorStart => (completion_tag::GENERATOR_START, Value::UNDEFINED),
            Self::Return(value) => (completion_tag::RETURN, value),
            Self::Yield(value) => (completion_tag::YIELD, value),
            Self::Await(value) => (completion_tag::AWAIT, value),
        };
        writer.u8(tag);
        writer.value(value);
        Ok(())
    }
    fn unsnap(reader: &mut Reader<'_>) -> SnapshotResult<Self> {
        let tag = reader.u8()?;
        let value = reader.value()?;
        Ok(match tag {
            completion_tag::GENERATOR_START => Self::GeneratorStart,
            completion_tag::RETURN => Self::Return(value),
            completion_tag::YIELD => Self::Yield(value),
            completion_tag::AWAIT => Self::Await(value),
            _ => return Err(SnapshotError("invalid snapshot completion".into())),
        })
    }
}
