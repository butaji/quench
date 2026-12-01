use super::*;

impl Lowering<'_, '_> {
    /// The returned `value` of `representation`, converted to the `format` of the number result and widened to a word.
    pub(super) fn number_return_word(
        &mut self,
        format: NativeNumberResult,
        representation: Representation,
        value: ir::Value,
    ) -> ir::Value {
        match (format, representation) {
            (NativeNumberResult::Int32, representation) => {
                let integer = match representation {
                    Representation::Int32 => value,
                    Representation::Float64 => {
                        self.raw_unary(Unary::ToSignedSaturating(Lane::I32), value)
                    }
                    Representation::Int64 | Representation::Tagged => {
                        unreachable!("typed numeric return")
                    }
                };
                self.raw_unary(Unary::ZeroExtend(Lane::I64), integer)
            }
            (NativeNumberResult::Float64, Representation::Int32) => {
                let number = self.raw_unary(Unary::FromSigned(Lane::F64), value);
                self.raw_unary(Unary::Bitcast(Lane::I64), number)
            }
            (NativeNumberResult::Float64, Representation::Float64) => {
                self.raw_unary(Unary::Bitcast(Lane::I64), value)
            }
            (_, Representation::Int64 | Representation::Tagged) => {
                unreachable!("typed numeric return")
            }
        }
    }
}
