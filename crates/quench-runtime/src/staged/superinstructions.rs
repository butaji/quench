//! The superinstruction rows: a `SuperConstArrayObject2` record makes a constant array, runs two
//! `Binary` operations and makes an object pair. Its step is the composition of the rows its parts
//! would run on their own (`Allocation::ConstArray`, `Binary`, `Allocation::ObjectPair`), each through
//! the frame method that row uses. Its four parts are the program's superinstruction table entry the
//! record names, which the decode reads from the caller's program.

use super::*;

use super::op_kind::kind_types::{AllocateFields, BinaryFields};

// The two binary rows are stored by value in the decoded operation.
impl Copy for BinaryFields {}
impl Clone for BinaryFields {
    fn clone(&self) -> Self {
        *self
    }
}

impl BinaryFields {
    /// The `Binary` part `instruction` is, over register or constant operands; `None` for any other record.
    fn decode(instruction: WideInstruction) -> Option<Self> {
        if !computes_binary(instruction.op()) {
            return None;
        }
        let (left, right) = (instruction.operand_b(), instruction.operand_c());
        if !(super::generic::is_value_operand(left) && super::generic::is_value_operand(right)) {
            return None;
        }
        Some(Self {
            destination: instruction.result_register(),
            left,
            right,
            operator: instruction.binary_operator(),
        })
    }
}

/// A `SuperConstArrayObject2` record's parts, as its step runs them: the constant array (into its
/// part's register), the two binary operations, then the object pair, which defines the record's
/// own `destination`. Each allocation carries its own proof: a proof is linear, so the two
/// operations never share one.
#[derive(Clone, Copy)]
pub(crate) struct ConstArrayPair<P> {
    array: Register,
    array_allocation: Allocation,
    array_proof: P,
    first: BinaryFields,
    second: BinaryFields,
    object: Allocation,
    object_proof: P,
    destination: Register,
}

impl<P> ConstArrayPair<P> {
    /// The pair `instruction` (a `SuperConstArrayObject2` record) denotes, given its four parts `code`
    /// (the superinstruction table entry it names): a constant array, two `Binary` parts and an object
    /// pair, in that order. `None` for any other parts. `proofs` is the same source a single allocation
    /// row decodes its proof from; it is asked once for the array and once for the object, in that order,
    /// and only once the parts are known to be a pair.
    pub(crate) fn decode<F: FnMut() -> P>(
        instruction: WideInstruction,
        code: [WideInstruction; 4],
        mut proofs: F,
    ) -> Option<Self> {
        let [array, first, second, object] = code;
        let (array_register, array_allocation @ Allocation::ConstArray { .. }) =
            Allocation::decode(array, &[])?
        else {
            return None;
        };
        let (_, object_allocation @ Allocation::ObjectPair { .. }) =
            Allocation::decode(object, &[])?
        else {
            return None;
        };
        let first = BinaryFields::decode(first)?;
        let second = BinaryFields::decode(second)?;
        Some(Self {
            array: array_register,
            array_allocation,
            array_proof: proofs(),
            first,
            second,
            object: object_allocation,
            object_proof: proofs(),
            destination: instruction.result_register(),
        })
    }
}

/// Run a pair (`Operation::SuperConstArrayObject2`): each part's row in order, stopping at the first
/// part the frame does not answer (`Step::Unresolved`), which the record's miss then runs from its start.
/// Nothing after that part has run, and the constant array is a fresh allocation the miss repeats.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn step<S: NumericStage, F: ArithFrame<S> + AllocationFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    pair: ConstArrayPair<S::Proof>,
) -> Step<S::Word, F::Control> {
    let array = AllocateFields {
        destination: pair.array,
        allocation: pair.array_allocation,
        proof: pair.array_proof,
    };
    let object = AllocateFields {
        destination: pair.destination,
        allocation: pair.object,
        proof: pair.object_proof,
    };
    crate::specialize_rows!(Step::Value(_) =>
        super::heap::allocation_row(stage, frame, array),
        super::generic::binary_row(stage, frame, pair.first),
        super::generic::binary_row(stage, frame, pair.second),
        super::heap::allocation_row(stage, frame, object),
    )
}
