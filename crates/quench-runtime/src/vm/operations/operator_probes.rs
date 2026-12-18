//! VM operations: an operator decided without guest code, by its plan (`staged::relation_probes`,
//! `staged::binary_probes`), which every tier and the lane run.

use super::*;
use crate::staged::{BinaryProbe, RelationProbe, binary_probes, is_relation, relation_probes};

impl Vm {
    /// The value of `left operator right` where a probe of the operator's plan decides it without guest
    /// code: a relation's decision, else a value, which may be allocated; `None` leaves it to the full
    /// algorithm.
    pub fn binary_without_guest(
        &mut self,
        p: &ResidualProgram,
        operator: u32,
        left: Value,
        right: Value,
    ) -> Option<Value> {
        if is_relation(operator) {
            return self
                .relation_without_guest(operator, left, right)
                .map(Value::boolean);
        }
        if operator >= BINARY_OP_EXACT_ADD {
            return self.extended_binary_without_guest(p, operator, left, right);
        }
        binary_probes(operator)
            .iter()
            .find_map(|probe| self.binary_probe(p, *probe, operator, [left, right]))
    }

    /// One value probe's answer, or `None` where it declines.
    fn binary_probe(
        &mut self,
        p: &ResidualProgram,
        probe: BinaryProbe,
        operator: u32,
        [left, right]: [Value; 2],
    ) -> Option<Value> {
        match probe {
            BinaryProbe::Concat => self.primitive_concatenation(p, left, right),
            BinaryProbe::Immediate => self.immediate_binary(operator, left, right),
            BinaryProbe::Exponent => Some(Value::number(exponentiate(
                left.as_number()?,
                right.as_number()?,
            ))),
            BinaryProbe::BigInts => self.bigint_binary_value(operator, left, right),
        }
    }

    /// `left operator right` where a probe of the operator's plan decides it without guest code;
    /// `None` leaves it to the full algorithm.
    pub fn relation_without_guest(
        &mut self,
        operator: u32,
        left: Value,
        right: Value,
    ) -> Option<bool> {
        // Two strings first, under every language's equality: their texts decide it, and they are most of
        // what the rows leave here (a key, a character).
        if let Some(holds) = self.string_equality(operator, left, right) {
            return Some(holds);
        }
        relation_probes(operator)
            .iter()
            .find_map(|probe| self.relation_probe(*probe, operator, left, right))
    }

    /// One probe's answer, or `None` where it declines.
    fn relation_probe(
        &mut self,
        probe: RelationProbe,
        operator: u32,
        left: Value,
        right: Value,
    ) -> Option<bool> {
        match probe {
            RelationProbe::Numbers => number_relation(operator, left, right),
            // In line: the lane leaves here every strict pair its words did not decide (two strings).
            RelationProbe::StrictEqual => {
                let negated = equality_operator(operator)?.1;
                Some(self.strict_equal(left, right) != negated)
            }
            // In line: the lane leaves here every value-equality pair its words did not decide.
            RelationProbe::ValueEqual => self.value_equal_without_guest(operator, left, right),
            _ => self.relation_probe_unnumbered(probe, operator, left, right),
        }
    }

    /// The probes past `Numbers`, kept out of line: inlined, the value classifications their
    /// equality tests share are speculated ahead of every relation's probe loop, two Numbers'
    /// included.
    #[inline(never)]
    fn relation_probe_unnumbered(
        &mut self,
        probe: RelationProbe,
        operator: u32,
        left: Value,
        right: Value,
    ) -> Option<bool> {
        match probe {
            RelationProbe::LooseUnconverted => {
                let negated = equality_operator(operator)?.1;
                Some(self.equal_without_conversion(left, right)? != negated)
            }
            RelationProbe::Identity => self.identity_equality(operator, left, right),
            _ => self.relation_probe_other(probe, operator, left, right),
        }
    }

    fn relation_probe_other(
        &mut self,
        probe: RelationProbe,
        operator: u32,
        left: Value,
        right: Value,
    ) -> Option<bool> {
        match probe {
            RelationProbe::InstanceOf => self.ordinary_instanceof(left, right),
            RelationProbe::PlainIn => self.plain_in(operator, left, right),
            RelationProbe::Strings => self.string_relation(operator, left, right),
            RelationProbe::BigInts => self.bigint_relation(operator, left, right),
            RelationProbe::Primitives => self.primitive_comparison(operator, left, right),
            RelationProbe::NumberTruth => self.number_truth(operator, left, right),
            RelationProbe::Numbers
            | RelationProbe::LooseUnconverted
            | RelationProbe::StrictEqual
            | RelationProbe::ValueEqual
            | RelationProbe::Identity => None,
        }
    }

    /// The `NumberTruth` probe, kept out of line: inlined, its whole arithmetic table is
    /// speculated ahead of every relation's probe dispatch, strings' included.
    #[inline(never)]
    fn number_truth(&mut self, operator: u32, left: Value, right: Value) -> Option<bool> {
        self.number_binary(operator, left, right)?.truthiness()
    }
}
