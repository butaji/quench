//! The Wasm operator layer of the scalar family (`MachineStage`): each operator composed from the machine's rows,
//! with the flag words of its comparisons and the signed remainder's divisor.
use super::*;

impl Emitter<'_, '_> {
    /// A comparison's flag as the `I32` word the stage contract names.
    fn flag_word(&mut self, flag: ir::Value) -> ir::Value {
        self.raw_unary(quench_runtime::staged::machine::Staged::hand_emit(), Unary::ZeroExtend(Lane::I32), flag)
    }

    /// `MIN % -1` is 0; the machine division would fault, so the divisor is 1 there.
    fn signed_remainder(&mut self, left: ir::Value, right: ir::Value) -> ir::Value {
        let lane = self.raw_lane(quench_runtime::staged::machine::Staged::hand_emit(), left);
        let minus_one = self.raw_const(quench_runtime::staged::machine::Staged::hand_emit(), lane, -1);
        let negative_one = self.raw_compare(quench_runtime::staged::machine::Staged::hand_emit(), Relation::Equal, right, minus_one);
        let one = self.raw_const(quench_runtime::staged::machine::Staged::hand_emit(), lane, 1);
        let divisor = self.raw_select(quench_runtime::staged::machine::Staged::hand_emit(), negative_one, one, right);
        self.raw_binary(quench_runtime::staged::machine::Staged::hand_emit(), Binary::RemainderSigned, left, divisor)
    }

    /// The low bits of `value` as `narrow`, sign-extended back to its width.
    fn sign_extend(&mut self, narrow: Lane, value: ir::Value) -> ir::Value {
        let wide = self.raw_lane(quench_runtime::staged::machine::Staged::hand_emit(), value);
        let low = self.raw_unary(quench_runtime::staged::machine::Staged::hand_emit(), Unary::Narrow(narrow), value);
        self.raw_unary(quench_runtime::staged::machine::Staged::hand_emit(), Unary::SignExtend(wide), low)
    }
}

quench_runtime::projection!(Emitter<'_, '_> => Emit);

impl MachineStage for Emitter<'_, '_> {
    type Exit = Infallible;

    fn constant(&mut self, width: Width, value: i64) -> ir::Value {
        self.raw_const(quench_runtime::staged::machine::Staged::hand_emit(), width.into(), value)
    }

    fn operate(
        &mut self,
        operator: IntegerBinary,
        _width: Width,
        left: ir::Value,
        right: ir::Value,
    ) -> ir::Value {
        match operator.machine() {
            MachineOperator::Relation(relation) => {
                let flag = self.raw_compare(quench_runtime::staged::machine::Staged::hand_emit(), relation, left, right);
                self.flag_word(flag)
            }
            MachineOperator::Binary(operation) => self.raw_binary(quench_runtime::staged::machine::Staged::hand_emit(), operation, left, right),
            MachineOperator::SignedRemainder => self.signed_remainder(left, right),
        }
    }

    fn operate_unary(
        &mut self,
        operator: IntegerUnary,
        _width: Width,
        value: ir::Value,
    ) -> ir::Value {
        match operator {
            IntegerUnary::EqualZero => {
                let flag = self.raw_compare_imm(quench_runtime::staged::machine::Staged::hand_emit(), Relation::Equal, value, 0);
                self.flag_word(flag)
            }
            IntegerUnary::LeadingZeros => self.raw_unary(quench_runtime::staged::machine::Staged::hand_emit(), Unary::LeadingZeros, value),
            IntegerUnary::TrailingZeros => self.raw_unary(quench_runtime::staged::machine::Staged::hand_emit(), Unary::TrailingZeros, value),
            IntegerUnary::PopulationCount => self.raw_unary(quench_runtime::staged::machine::Staged::hand_emit(), Unary::PopulationCount, value),
            IntegerUnary::ExtendSigned8 => self.sign_extend(Lane::I8, value),
            IntegerUnary::ExtendSigned16 => self.sign_extend(Lane::I16, value),
            IntegerUnary::ExtendSigned32 => self.sign_extend(Lane::I32, value),
        }
    }

    fn operate_float(
        &mut self,
        operator: FloatBinary,
        _: Float,
        left: ir::Value,
        right: ir::Value,
    ) -> ir::Value {
        if let Some(relation) = row(&FLOAT_RELATIONS, operator) {
            let flag = self.raw_compare(quench_runtime::staged::machine::Staged::hand_emit(), relation, left, right);
            return self.flag_word(flag);
        }
        let operation = row(&FLOAT_ROWS, operator).expect("a float arithmetic operator");
        self.raw_binary(quench_runtime::staged::machine::Staged::hand_emit(), operation, left, right)
    }

    fn operate_float_unary(
        &mut self,
        operator: FloatUnary,
        _: Float,
        value: ir::Value,
    ) -> ir::Value {
        let operation = row(&FLOAT_UNARIES, operator).expect("a float unary operator");
        self.raw_unary(quench_runtime::staged::machine::Staged::hand_emit(), operation, value)
    }

    fn float_unordered(&mut self, _: Float, left: ir::Value, right: ir::Value) -> ir::Value {
        let flag = self.raw_compare(quench_runtime::staged::machine::Staged::hand_emit(), Relation::FloatUnordered, left, right);
        self.flag_word(flag)
    }

    fn float_constant(&mut self, float: Float, bits: u64) -> ir::Value {
        self.raw_const(quench_runtime::staged::machine::Staged::hand_emit(), float.into(), bits as i64)
    }

    fn select(&mut self, flag: ir::Value, taken: ir::Value, other: ir::Value) -> ir::Value {
        self.raw_select(quench_runtime::staged::machine::Staged::hand_emit(), flag, taken, other)
    }

    /// The truncated float, against the bounds of the integers, in the double precision both
    /// float widths promote to exactly.
    fn truncation_overflows(&mut self, truncation: Truncation, value: ir::Value) -> ir::Value {
        let wide = match truncation.float {
            Float::F32 => self.raw_unary(quench_runtime::staged::machine::Staged::hand_emit(), Unary::Promote, value),
            Float::F64 => value,
        };
        let truncated = self.raw_unary(quench_runtime::staged::machine::Staged::hand_emit(), Unary::Truncate, wide);
        let (lower, limit) = truncation_limits(truncation.width.bits(), truncation.signed);
        let lower = self.raw_const(quench_runtime::staged::machine::Staged::hand_emit(), Lane::F64, lower.to_bits() as i64);
        let limit = self.raw_const(quench_runtime::staged::machine::Staged::hand_emit(), Lane::F64, limit.to_bits() as i64);
        let below = self.raw_compare(quench_runtime::staged::machine::Staged::hand_emit(), Relation::FloatLess, truncated, lower);
        let above = self.raw_compare(quench_runtime::staged::machine::Staged::hand_emit(), Relation::FloatGreaterEqual, truncated, limit);
        let overflow = self.raw_binary(quench_runtime::staged::machine::Staged::hand_emit(), Binary::Or, below, above);
        self.flag_word(overflow)
    }

    fn convert(&mut self, operator: Conversion, value: ir::Value) -> ir::Value {
        let result = of_in_lane(scalar_ir(operator.result_type()));
        self.raw_unary(quench_runtime::staged::machine::Staged::hand_emit(), conversion_row(operator, result), value)
    }

    fn trap_when(
        &mut self,
        flag: ir::Value,
        trap: quench_runtime::WasmTrap,
    ) -> Result<(), Infallible> {
        self.trap_if(flag, trap);
        Ok(())
    }
}
