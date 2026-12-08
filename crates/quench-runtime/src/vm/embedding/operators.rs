//! embedding API: operators.

use super::*;

impl Vm {
    pub(crate) fn embedding_strict_equal(
        &self,
        left: RootId,
        right: RootId,
    ) -> Result<bool, JsError> {
        Ok(self.strict_equal(self.embedding_value(left)?, self.embedding_value(right)?))
    }

    pub(crate) fn embedding_instanceof(
        &mut self,
        value: RootId,
        constructor: RootId,
    ) -> Result<bool, JsError> {
        let value = self.embedding_value(value)?;
        let constructor = self.embedding_value(constructor)?;
        let program = self.embedding_program()?;
        self.instanceof(&program, value, constructor)
    }

    pub(crate) fn embedding_to_string(&mut self, root: RootId) -> Result<String, JsError> {
        let value = self.embedding_value(root)?;
        let program = self.embedding_program()?;
        self.to_string(&program, value)
    }

    pub(crate) fn embedding_to_string_code_units(
        &mut self,
        root: RootId,
    ) -> Result<Vec<u16>, JsError> {
        let value = self.embedding_value(root)?;
        let program = self.embedding_program()?;
        Ok(self
            .coerce_js_string(&program, value)?
            .units()
            .wide()
            .into_owned())
    }

    pub(crate) fn embedding_to_number(&mut self, root: RootId) -> Result<f64, JsError> {
        let value = self.embedding_value(root)?;
        let program = self.embedding_program()?;
        self.to_number(&program, value)
    }

    pub(crate) fn embedding_arithmetic(
        &mut self,
        operation: crate::NativeArithmetic,
        left: RootId,
        right: RootId,
    ) -> Result<Value, JsError> {
        use crate::NativeArithmetic;
        use oxc_ast::ast::BinaryOperator;
        let operation = match operation {
            NativeArithmetic::Add => BinaryOperator::Addition,
            NativeArithmetic::Multiply => BinaryOperator::Multiplication,
            NativeArithmetic::Divide => BinaryOperator::Division,
            NativeArithmetic::BitwiseAnd => BinaryOperator::BitwiseAnd,
        };
        let left = self.embedding_value(left)?;
        let right = self.embedding_value(right)?;
        let program = self.embedding_program()?;
        self.binary(&program, operation as u32, left, right)
    }

    pub(crate) fn embedding_array_primordial(
        &mut self,
        method: crate::ArrayPrimordial,
        this: RootId,
        args: &[RootId],
    ) -> Result<Value, JsError> {
        use crate::ArrayPrimordial;
        let this = self.embedding_value(this)?;
        let args = self.embedding_arguments(args)?;
        let program = self.embedding_program()?;
        match method {
            ArrayPrimordial::IndexOf => self.array_index_of_native(&program, this, &args),
            ArrayPrimordial::Push => self.array_push_native(&program, this, &args),
            ArrayPrimordial::Splice => self.array_splice_native(&program, this, &args),
        }
    }

    pub(crate) fn embedding_numeric_update(
        &mut self,
        root: RootId,
        decrement: bool,
    ) -> Result<Value, JsError> {
        let value = self.embedding_value(root)?;
        let program = self.embedding_program()?;
        let numeric = self.to_numeric(&program, value)?;
        self.with_call_roots(
            [numeric].into_iter().filter(|value| value.is_heap()),
            |vm| vm.numeric_update(&program, numeric, decrement),
        )
    }

    pub(crate) fn embedding_subtract(
        &mut self,
        left: RootId,
        right: RootId,
    ) -> Result<Value, JsError> {
        self.embedding_binary(
            oxc_ast::ast::BinaryOperator::Subtraction as u32,
            left,
            right,
        )
    }

    pub(crate) fn embedding_greater_than(
        &mut self,
        left: RootId,
        right: RootId,
    ) -> Result<bool, JsError> {
        self.embedding_relational(
            super::super::operations::RelationalOperator::GreaterThan,
            left,
            right,
        )
    }

    pub(crate) fn embedding_greater_equal(
        &mut self,
        left: RootId,
        right: RootId,
    ) -> Result<bool, JsError> {
        self.embedding_relational(
            super::super::operations::RelationalOperator::GreaterEqual,
            left,
            right,
        )
    }

    pub(super) fn embedding_relational(
        &mut self,
        operator: super::super::operations::RelationalOperator,
        left: RootId,
        right: RootId,
    ) -> Result<bool, JsError> {
        let result = self.embedding_binary(operator as u32, left, right)?;
        Ok(self.truthy(result))
    }

    pub(crate) fn embedding_bitwise_or(
        &mut self,
        left: RootId,
        right: RootId,
    ) -> Result<Value, JsError> {
        self.embedding_binary(oxc_ast::ast::BinaryOperator::BitwiseOR as u32, left, right)
    }

    /// The binary operator `operator` of two rooted values.
    pub(super) fn embedding_binary(
        &mut self,
        operator: u32,
        left: RootId,
        right: RootId,
    ) -> Result<Value, JsError> {
        let left = self.embedding_value(left)?;
        let right = self.embedding_value(right)?;
        let program = self.embedding_program()?;
        self.binary(&program, operator, left, right)
    }

    pub(crate) fn embedding_truthy(&self, root: RootId) -> Result<bool, JsError> {
        Ok(self.truthy(self.embedding_value(root)?))
    }

    pub(crate) fn embedding_same_value(
        &self,
        left: RootId,
        right: RootId,
    ) -> Result<bool, JsError> {
        Ok(self.same_value(self.embedding_value(left)?, self.embedding_value(right)?))
    }

    pub(crate) fn embedding_plain_data_equal(
        &self,
        left: RootId,
        right: RootId,
    ) -> Result<bool, JsError> {
        Ok(self.plain_data_equal(self.embedding_value(left)?, self.embedding_value(right)?))
    }

    pub(crate) fn embedding_equal(&mut self, left: RootId, right: RootId) -> Result<bool, JsError> {
        let left = self.embedding_value(left)?;
        let right = self.embedding_value(right)?;
        let program = self.embedding_program()?;
        self.equal(&program, left, right)
    }
}
