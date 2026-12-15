use crate::bytecode::Emit as _;
use super::*;
use crate::bytecode::ARRAY_LITERAL_WINDOW;
use smallvec::SmallVec;

impl FunctionCompiler<'_, '_> {
    pub(super) fn array_expression(&mut self, value: &ArrayExpression<'_>) -> Register {
        if value
            .elements
            .iter()
            .any(|item| matches!(item, ArrayExpressionElement::SpreadElement(_)))
        {
            return self.array_expression_with_spread(value);
        }
        let dst = self.reg();
        if self.const_array_literal(dst, value) {
            return dst;
        }
        if self.short_array_literal(dst, value) {
            return dst;
        }
        self.emit(
            Op::MakeArray,
            dst,
            Register::from_raw(0),
            Register::from_raw(0),
            value.elements.len() as u32,
        );
        let element_temporaries = self.regs.next_reg;
        for (index, item) in value.elements.iter().enumerate() {
            let Some(expr) = item.as_expression() else {
                continue;
            };
            let item = self.expression(expr);
            self.emit(
                Op::DefineArrayElement,
                item,
                dst,
                Register::from_raw(0),
                index as u32,
            );
            self.regs.next_reg = element_temporaries;
        }
        dst
    }

    /// An array literal of constant elements, made as one constant run: true when it was emitted.
    fn const_array_literal(&mut self, dst: Register, value: &ArrayExpression<'_>) -> bool {
        let constants = value
            .elements
            .iter()
            .map(|item| item.as_expression().and_then(binding_time::expression))
            .collect::<Option<Vec<_>>>();
        let Some(constants) = constants else {
            return false;
        };
        if constants.is_empty() || constants.len() > u16::MAX as usize {
            return false;
        }
        let start = self.owner.constant_run(constants);
        self.emit_make_const_array(dst, value.elements.len() as u16, start);
        true
    }

    /// A short literal without holes (`literal_element_values`) made into `dst`: its
    /// element definitions follow `MakeArray` back to back. `false` emits nothing.
    fn short_array_literal(&mut self, dst: Register, value: &ArrayExpression<'_>) -> bool {
        let element_temporaries = self.regs.next_reg;
        let Some(values) = self.literal_element_values(value) else {
            return false;
        };
        self.emit(
            Op::MakeArray,
            dst,
            Register::from_raw(0),
            Register::from_raw(0),
            values.len() as u32,
        );
        for (index, item) in values.into_iter().enumerate() {
            self.emit(
                Op::DefineArrayElement,
                item,
                dst,
                Register::from_raw(0),
                index as u32,
            );
        }
        self.regs.next_reg = element_temporaries;
        true
    }

    /// The registers holding a short literal's elements, every one evaluated before the
    /// array is made, which no code can observe: its definitions then follow `MakeArray`
    /// back to back, which the lane makes as a hole array and then defines (`Operation::DefineElement`).
    /// A value read from a register that a later element could assign is copied first; the
    /// last element's is read as it stands.
    /// `None` for a literal with holes or past the window, which define as they go.
    fn literal_element_values(
        &mut self,
        value: &ArrayExpression<'_>,
    ) -> Option<SmallVec<[Register; ARRAY_LITERAL_WINDOW]>> {
        if value.elements.len() > ARRAY_LITERAL_WINDOW {
            return None;
        }
        let expressions = value
            .elements
            .iter()
            .map(ArrayExpressionElement::as_expression)
            .collect::<Option<SmallVec<[_; ARRAY_LITERAL_WINDOW]>>>()?;
        let mut values = SmallVec::new();
        let last = expressions.len().saturating_sub(1);
        for (index, expression) in expressions.into_iter().enumerate() {
            if index < last {
                // Each element but the last is computed into its own register, so a later
                // element's assignment cannot change it.
                let slot = self.reg();
                self.expression_into(expression, slot);
                values.push(slot);
            } else {
                values.push(self.expression(expression));
            }
        }
        Some(values)
    }

    fn array_expression_with_spread(&mut self, value: &ArrayExpression<'_>) -> Register {
        let elements = value
            .elements
            .iter()
            .map(|item| match item {
                ArrayExpressionElement::SpreadElement(spread) => {
                    AccumulatedElement::Spread(&spread.argument)
                }
                ArrayExpressionElement::Elision(_) => AccumulatedElement::Hole,
                item => AccumulatedElement::Value(item.as_expression().expect("array element")),
            })
            .collect::<Vec<_>>();
        self.accumulated_array(&elements)
    }

    /// ArrayAccumulation into a fresh array: the elements before the first spread have static
    /// indices; the rest append at the array's length, which tracks the next index.
    pub(super) fn accumulated_array(
        &mut self,
        elements: &[AccumulatedElement<'_, '_>],
    ) -> Register {
        let dst = self.reg();
        let prefix = elements
            .iter()
            .position(|element| matches!(element, AccumulatedElement::Spread(_)))
            .unwrap_or(elements.len());
        self.emit_make_array(dst, prefix);
        let element_temporaries = self.regs.next_reg;
        let mut holes = 0u32;
        for (index, element) in elements.iter().enumerate() {
            let (expression, spread) = match *element {
                AccumulatedElement::Hole => {
                    holes += u32::from(index >= prefix);
                    continue;
                }
                AccumulatedElement::Value(expression) => (expression, false),
                AccumulatedElement::Spread(source) => (source, true),
            };
            let value = self.expression(expression);
            if index < prefix {
                self.define_prefix_element(dst, value, index);
            } else {
                self.append_array(dst, Some(value), spread, holes);
                holes = 0;
            }
            self.regs.next_reg = element_temporaries;
        }
        if holes > 0 {
            self.append_array(dst, None, false, holes);
        }
        dst
    }

    /// Makes the array `dst` with `prefix` elements to define by index (`MakeArray`).
    fn emit_make_array(&mut self, dst: Register, prefix: usize) {
        self.emit(
            Op::MakeArray,
            dst,
            Register::from_raw(0),
            Register::from_raw(0),
            prefix as u32,
        );
    }

    /// Defines the element at static `index` of the array `dst`: one of the elements before the first spread.
    fn define_prefix_element(&mut self, dst: Register, value: Register, index: usize) {
        self.emit(
            Op::DefineArrayElement,
            value,
            dst,
            Register::from_raw(0),
            index as u32,
        );
    }

    /// Appends `value` (or `holes` holes when it is `None`) to the array in `dst`.
    fn append_array(&mut self, dst: Register, value: Option<Register>, spread: bool, holes: u32) {
        self.emit_append_array(dst, value, spread, holes);
    }
}

/// One item of ArrayAccumulation, shared by array literals and spread argument lists.
#[derive(Clone, Copy)]
pub(super) enum AccumulatedElement<'e, 'a> {
    Hole,
    Value(&'e Expression<'a>),
    Spread(&'e Expression<'a>),
}
