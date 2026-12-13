//! The Wasm operator layer of the scalar family (`MachineStage`): each operator is a staged rule over the
//! machine's primitives (`staged::scalar_stage_rules`, `staged::emitted_words`). The float rows an operator maps
//! to are chosen here, from the tables of `scalar.rs`, and passed to the rules as data.
use super::*;
use quench_runtime::staged::{emitted_words as words, scalar_stage_rules as rules};

quench_runtime::projection!(Emitter<'_, '_> => Emit);

impl MachineStage for Emitter<'_, '_> {
    type Exit = Infallible;

    fn constant(&mut self, width: Width, value: i64) -> ir::Value {
        words::constant(self, width.into(), value)
    }

    fn operate(
        &mut self,
        operator: IntegerBinary,
        _width: Width,
        left: ir::Value,
        right: ir::Value,
    ) -> ir::Value {
        rules::operate(self, operator, left, right)
    }

    fn operate_unary(
        &mut self,
        operator: IntegerUnary,
        _width: Width,
        value: ir::Value,
    ) -> ir::Value {
        rules::operate_unary(self, operator, value)
    }

    fn operate_float(
        &mut self,
        operator: FloatBinary,
        _: Float,
        left: ir::Value,
        right: ir::Value,
    ) -> ir::Value {
        match row(&FLOAT_RELATIONS, operator) {
            Some(relation) => rules::comparison(self, relation, left, right),
            None => {
                let operation = row(&FLOAT_ROWS, operator).expect("a float arithmetic operator");
                words::binary(self, operation, left, right)
            }
        }
    }

    fn operate_float_unary(
        &mut self,
        operator: FloatUnary,
        _: Float,
        value: ir::Value,
    ) -> ir::Value {
        let operation = row(&FLOAT_UNARIES, operator).expect("a float unary operator");
        words::unary(self, operation, value)
    }

    fn float_unordered(&mut self, _: Float, left: ir::Value, right: ir::Value) -> ir::Value {
        rules::comparison(self, Relation::FloatUnordered, left, right)
    }

    fn float_constant(&mut self, float: Float, bits: u64) -> ir::Value {
        words::constant(self, float.into(), bits as i64)
    }

    fn select(&mut self, flag: ir::Value, taken: ir::Value, other: ir::Value) -> ir::Value {
        words::select(self, flag, taken, other)
    }

    fn truncation_overflows(&mut self, truncation: Truncation, value: ir::Value) -> ir::Value {
        rules::truncation_overflows(self, truncation, value)
    }

    fn convert(&mut self, operator: Conversion, value: ir::Value) -> ir::Value {
        let result = of_in_lane(scalar_ir(operator.result_type()));
        words::unary(self, conversion_row(operator, result), value)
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
