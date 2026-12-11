//! The split of a span's units and a call window's arguments into the two halves of a product word.

use crate::staged::Passed;
use crate::staged::abstract_stage::AbstractValue;
use crate::staged::spans::UnitSpan;

/// A unit span of the product, as the inner stage's span and the abstract stage's.
pub(super) fn split_span<W>(
    span: UnitSpan<(W, AbstractValue)>,
) -> (UnitSpan<W>, UnitSpan<AbstractValue>) {
    let UnitSpan {
        form,
        units,
        length,
    } = span;
    (
        UnitSpan {
            form,
            units: units.0,
            length: length.0,
        },
        UnitSpan {
            form,
            units: units.1,
            length: length.1,
        },
    )
}

/// A call window's passed words of the product, as the inner stage's and the abstract stage's.
pub(super) fn split_passed<'a, W>(
    passed: Passed<'a, (W, AbstractValue)>,
) -> (Passed<'a, W>, Passed<'a, AbstractValue>) {
    match passed {
        Passed::Window { arguments, count } => (
            Passed::Window {
                arguments: arguments.0,
                count,
            },
            Passed::Window {
                arguments: arguments.1,
                count,
            },
        ),
        Passed::List { file, registers } => (
            Passed::List {
                file: file.0,
                registers,
            },
            Passed::List {
                file: file.1,
                registers,
            },
        ),
    }
}
