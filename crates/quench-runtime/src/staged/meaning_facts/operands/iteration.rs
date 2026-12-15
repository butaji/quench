//! The operands of iteration rows: the iterators, results and key sources a loop's rows read.

use crate::bytecode::Register;
use crate::staged::meaning::operation_variants;
use crate::staged::protocol_values::ValueStep;
use crate::staged::{Operation, Protocol};

/// The register an iterator result check reads (`RequireIteratorResult`), where `operation` is one.
#[allow(unreachable_patterns)]
pub fn iterator_result_checked<W, P>(operation: Option<&Operation<W, P>>) -> Option<Register> {
    match operation {
        Some(Operation::RequireIteratorResult { register }) => Some(*register),
        None | Some(Operation::CountedLoop { .. } | operation_variants!()) => None,
    }
}

/// The iterator a loop's cleanup entry holds (`IteratorCleanupPush`), where `operation` is one.
#[allow(unreachable_patterns)]
pub fn iterator_cleanup_pushed<W, P>(operation: Option<&Operation<W, P>>) -> Option<Register> {
    match operation {
        Some(Operation::IteratorCleanupPush { iterator, .. }) => Some(*iterator),
        None | Some(Operation::CountedLoop { .. } | operation_variants!()) => None,
    }
}

/// The object register a `ForInStart` reads its key iterator from, where `operation` is one.
#[allow(unreachable_patterns)]
pub fn for_in_started_register<W, P>(operation: Option<&Operation<W, P>>) -> Option<Register> {
    match operation {
        Some(Operation::Protocol {
            step: Protocol::ForInStart,
            operands: [_, object],
            ..
        }) => *object,
        None | Some(Operation::CountedLoop { .. } | operation_variants!()) => None,
    }
}

/// The register a `GetAsyncIterator` reads its value from, where `operation` is one.
#[allow(unreachable_patterns)]
pub fn async_iterable_register<W, P>(operation: Option<&Operation<W, P>>) -> Option<Register> {
    match operation {
        Some(Operation::Protocol {
            step: Protocol::Value(ValueStep::GetAsyncIterator),
            operands: [_, source],
            ..
        }) => *source,
        None | Some(Operation::CountedLoop { .. } | operation_variants!()) => None,
    }
}
