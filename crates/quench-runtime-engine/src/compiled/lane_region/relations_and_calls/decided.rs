//! The int32 parts of a decided relation: its both-int test and its relation on the narrowed words.

use super::*;

impl Lowering<'_, '_> {
    /// Whether both `left` and `right` are int-tagged words, as a value of `Binary::And`.
    pub(super) fn both_int_tagged(&mut self, left: ir::Value, right: ir::Value) -> ir::Value {
        let (left_int, right_int) = (
            is_int_tagged(&mut self.builder, left),
            is_int_tagged(&mut self.builder, right),
        );
        self.raw_binary(Binary::And, left_int, right_int)
    }

    /// The relation `relation` of two int-tagged words, narrowed to int32 and compared as int32.
    pub(super) fn int32_relation(
        &mut self,
        relation: super::super::super::operations::NumberRelation,
        left: ir::Value,
        right: ir::Value,
    ) -> ir::Value {
        let (left_bits, right_bits) = (
            self.raw_unary(Unary::Narrow(Lane::I32), left),
            self.raw_unary(Unary::Narrow(Lane::I32), right),
        );
        quench_runtime::staged::number_machine::number_relation(
            &mut super::super::super::object_slots::emit(&mut self.builder),
            relation,
            left_bits,
            right_bits,
            NumberRelationDomain::Int32,
        )
    }
}
