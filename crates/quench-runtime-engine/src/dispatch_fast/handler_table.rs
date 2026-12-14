//! Handler table: the element read and write handlers and the lane table they fill.

use super::*;

/// The opcode of the catalog's keyed read: the element row whose record defines a result
/// register (`Decoder::Element`), whose generated row (`generated_row`) a register-keyed read runs.
pub(crate) const ELEMENT_READ: u16 = {
    let mut index = 0;
    loop {
        match Op::from_index(index) {
            Some(op)
                if matches!(
                    op.staged(),
                    Some(quench_runtime::bytecode::Decoder::Element)
                ) && matches!(
                    op.field_layout(InstructionField::A),
                    FieldLayout::ResultRegister
                ) =>
            {
                break index as u16;
            }
            Some(_) => index += 1,
            None => panic!("the catalog names a keyed read"),
        }
    }
};

/// The opcode of the catalog's keyed store: the element row whose record defines no result register
/// (`Decoder::Element`), whose generated row (`generated_row`) a register-keyed store runs.
pub(crate) const ELEMENT_WRITE: u16 = {
    let mut index = 0;
    loop {
        match Op::from_index(index) {
            Some(op)
                if matches!(
                    op.staged(),
                    Some(quench_runtime::bytecode::Decoder::Element)
                ) && !matches!(
                    op.field_layout(InstructionField::A),
                    FieldLayout::ResultRegister
                ) =>
            {
                break index as u16;
            }
            Some(_) => index += 1,
            None => panic!("the catalog names a keyed store"),
        }
    }
};

/// Groups match the static symbols named by a linked image. The last
/// group is padded with empty handlers beyond the opcode catalog.
pub(crate) const TABLE_ROW: u16 = 16;
pub(crate) const TABLE_ROWS: usize = Op::COUNT.div_ceil(TABLE_ROW as usize);

/// The records of a for-of step after its iteration `Call` (`for_of_step_in_lane`), by offset
/// from it: the `done` read of the step's result, then its test.
/// The for-of step's `RequireIteratorResult`, whose otherwise unused `a` the compiler sets
/// when the step's value goes only to an array pattern (`FunctionCompiler::for_iterable`).
pub(super) const FOR_OF_REQUIRE_RESULT: usize = 1;

pub(super) const FOR_OF_DONE_READ: usize = 2;

pub(super) const FOR_OF_DONE_TEST: usize = 3;

#[quench_macros::ext(ForOfTestOps1)]
impl ForOfTest {
    /// The offset of the record that leaves the loop: the `Jump` after the test, or the
    /// threaded test itself.
    const fn exit(self) -> usize {
        match self {
            Self::Emitted => FOR_OF_DONE_TEST + 1,
            Self::Threaded => FOR_OF_DONE_TEST,
        }
    }

    /// The offset of the `value` read, which follows the record that leaves the loop.
    const fn value_read(self) -> usize {
        self.exit() + 1
    }

    /// The records the step spans, its `Call` through its `value` read.
    const fn records(self) -> usize {
        self.value_read() + 1
    }
}

/// The records of a destructuring step after its iteration `Call` (`binding_step_in_lane`), by
/// offset from it: the `done` read, its move to the pattern's done flag, the threaded test
/// leaving the step, and the `value` read.
pub(super) const BINDING_DONE_READ: usize = 2;

pub(super) const BINDING_DONE_MOVE: usize = 3;

pub(super) const BINDING_DONE_TEST: usize = 4;

pub(super) const BINDING_VALUE_READ: usize = 5;
