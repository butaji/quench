//! Lowering of Wasm operators: the dispatch over each operator family, and its numeric forms.

use crate::wasm::unsupported::WasmUnsupported;
use super::*;

/// How a scalar numeric operator lowers: i32 binary operators name their own
/// opcode; the remaining families carry their operator as a selector.
pub(super) enum NumericLowering {
    I32Binary(I32BinaryOperator),
    Selector(SelectorFamily, u32),
}

#[inline]
pub(super) fn numeric_operator(operator: &Operator<'_>) -> Option<NumericLowering> {
    I32BinaryOperator::from_wasm(operator)
        .map(NumericLowering::I32Binary)
        .or_else(|| {
            selector_numeric_operator(operator)
                .map(|(op, selector)| NumericLowering::Selector(op, selector))
        })
}

/// The selector families a scalar numeric operator can belong to, each with the lookup that
/// names its operator's selector, in the order the families are tried.
const SELECTOR_FAMILY_LOOKUPS: &[(SelectorFamily, SelectorLookup)] = &[
    (SelectorFamily::I32Unary, |operator| {
        I32UnaryOperator::from_wasm(operator).map(|op| op as u32)
    }),
    (SelectorFamily::I64Binary, |operator| {
        I64BinaryOperator::from_wasm(operator).map(|op| op as u32)
    }),
    (SelectorFamily::I64Unary, |operator| {
        I64UnaryOperator::from_wasm(operator).map(|op| op as u32)
    }),
    (SelectorFamily::ScalarConvert, |operator| {
        ScalarConversionOperator::from_wasm(operator).map(|op| op as u32)
    }),
    (SelectorFamily::F32Binary, |operator| {
        F32BinaryOperator::from_wasm(operator).map(|op| op as u32)
    }),
    (SelectorFamily::F32Unary, |operator| {
        F32UnaryOperator::from_wasm(operator).map(|op| op as u32)
    }),
    (SelectorFamily::F64Binary, |operator| {
        F64BinaryOperator::from_wasm(operator).map(|op| op as u32)
    }),
    (SelectorFamily::F64Unary, |operator| {
        F64UnaryOperator::from_wasm(operator).map(|op| op as u32)
    }),
];

/// The selector of a scalar numeric operator within its family, if the family names it.
type SelectorLookup = fn(&Operator<'_>) -> Option<u32>;

fn selector_numeric_operator(operator: &Operator<'_>) -> Option<(SelectorFamily, u32)> {
    SELECTOR_FAMILY_LOOKUPS
        .iter()
        .find_map(|(family, lookup)| lookup(operator).map(|selector| (*family, selector)))
}

impl Lowering<'_> {
    pub(super) fn operator(&mut self, operator: Operator<'_>) -> Result<(), Diagnostic> {
        self.previous = self.producer.take();
        if !self.reads_aliases(&operator) {
            self.materialize_aliases()?;
        }
        if self.control_operator(&operator)? {
            // Control operators bind labels at the current position.
            self.fusion_floor = self.code.len();
            return Ok(());
        }
        if self.structure_operator(&operator)? || self.value_operator(&operator)? {
            return Ok(());
        }
        self.scalar_or_shared_operator(operator)
    }

    /// Lowers the operators of the element, table and GC families; whether one was one.
    fn structure_operator(&mut self, operator: &Operator<'_>) -> Result<bool, Diagnostic> {
        Ok(self.element_operator(operator)?
            || self.table_operator(operator)?
            || self.gc_operator(operator)?)
    }

    /// Lowers the operators of the reference, wide integer, memory and SIMD families; whether
    /// one was one.
    fn value_operator(&mut self, operator: &Operator<'_>) -> Result<bool, Diagnostic> {
        Ok(self.reference_operator(operator)?
            || self.wide_integer_operator(operator)?
            || self.memory_operator(operator)?
            || self.simd_operator(operator)?)
    }

    /// Lowers an i31 or a scalar numeric operator, else one of the shared operators.
    fn scalar_or_shared_operator(&mut self, operator: Operator<'_>) -> Result<(), Diagnostic> {
        if let Some(op) = i31::I31Operator::from_wasm(&operator) {
            if self.path == Reachability::Live {
                let input = self.pop()?;
                let result = self.push()?;
                self.emit_emission(wasm_emit::i31_operation(result, input, op))?;
            }
            return Ok(());
        }
        if let Some(numeric) = numeric_operator(&operator) {
            return self.numeric_lowering(numeric);
        }
        self.shared_operator(operator)
    }

    /// Lowers a scalar numeric operator over the operand stack's values.
    fn numeric_lowering(&mut self, numeric: NumericLowering) -> Result<(), Diagnostic> {
        if self.path == Reachability::Dead {
            return Ok(());
        }
        let (family, selector) = match numeric {
            NumericLowering::I32Binary(operator) => return self.i32_binary(operator),
            NumericLowering::Selector(family, selector) => (family, selector),
        };
        if family == SelectorFamily::I64Binary
            && let Some(value) = self.top_i64_constant()
        {
            return self.i64_immediate_binary(value, selector);
        }
        self.selector_binary(family, selector)
    }

    /// An i64 binary operator whose right operand is the constant at the operand stack's top.
    fn i64_immediate_binary(&mut self, value: i16, selector: u32) -> Result<(), Diagnostic> {
        let position = self.pop_position()?;
        self.take_alias(position);
        let left = self.pop()?;
        let result = self.push()?;
        self.emit_emission(wasm_emit::i64_binary_immediate(
            result, left, value, selector,
        ))?;
        self.produced(result);
        Ok(())
    }

    /// A selector-coded operator over the operands it pops, whose result it pushes.
    fn selector_binary(&mut self, family: SelectorFamily, selector: u32) -> Result<(), Diagnostic> {
        let right = family.takes_right().then(|| self.pop()).transpose()?;
        let left = self.pop()?;
        let result = self.push()?;
        self.emit_emission(family.emit(result, left, right, selector))?;
        self.produced(result);
        Ok(())
    }

    /// The operators of the families every lowering shares: constants, locals, globals, calls,
    /// and the drop and nop operators.
    fn shared_operator(&mut self, operator: Operator<'_>) -> Result<(), Diagnostic> {
        match operator {
            Operator::I32Const { .. }
            | Operator::I64Const { .. }
            | Operator::F32Const { .. }
            | Operator::F64Const { .. }
            | Operator::V128Const { .. } => self.constant_operator(operator),
            Operator::GlobalGet { global_index } => self.global_get_or_set(global_index, false),
            Operator::GlobalSet { global_index } => self.global_get_or_set(global_index, true),
            Operator::LocalGet { local_index }
            | Operator::LocalSet { local_index }
            | Operator::LocalTee { local_index } => self.local_operator(&operator, local_index),
            Operator::Call { function_index } => self.call_operator(function_index, false),
            Operator::ReturnCall { function_index } => self.call_operator(function_index, true),
            Operator::Drop if self.path == Reachability::Live => self.pop().map(drop),
            Operator::Drop => Ok(()),
            Operator::Nop => Ok(()),
            operator => Err(Diagnostic::unsupported(
                self.name,
                WasmUnsupported::Operator(format!("{operator:?}")),
            )),
        }
    }

    /// A constant: an i32 or an i64 that fits 16 bits is an alias of its value, and any other
    /// constant is loaded into its operand's register.
    fn constant_operator(&mut self, operator: Operator<'_>) -> Result<(), Diagnostic> {
        match operator {
            Operator::I32Const { value } => self.alias_operator(Alias::I32(value)),
            Operator::I64Const { value } if i16::try_from(value).is_ok() => {
                self.alias_operator(Alias::I64(value as i16))
            }
            Operator::I64Const { .. }
            | Operator::F32Const { .. }
            | Operator::F64Const { .. }
            | Operator::V128Const { .. } => self.load_constant_operator(operator),
            _ => unreachable!(),
        }
    }

    /// Pushes `alias` as the operand of a constant, while the path is live.
    fn alias_operator(&mut self, alias: Alias) -> Result<(), Diagnostic> {
        if self.path == Reachability::Live {
            self.push_alias(alias)?;
        }
        Ok(())
    }

    /// Loads a constant that is no alias into its operand's register, while the path is live.
    fn load_constant_operator(&mut self, operator: Operator<'_>) -> Result<(), Diagnostic> {
        if self.path == Reachability::Dead {
            return Ok(());
        }
        let result = self.push()?;
        let value = match operator {
            Operator::I64Const { value } => WasmValue::I64(value),
            Operator::F32Const { value } => WasmValue::F32(value.bits()),
            Operator::F64Const { value } => WasmValue::F64(value.bits()),
            Operator::V128Const { value } => WasmValue::V128(u128::from_le_bytes(*value.bytes())),
            _ => unreachable!(),
        };
        self.load_scalar(result, value)
    }

    /// A read or a write of a Wasm local, in its register when the locals live in registers.
    fn local_operator(
        &mut self,
        operator: &Operator<'_>,
        local_index: u32,
    ) -> Result<(), Diagnostic> {
        if local_index >= u32::from(self.locals) {
            return Err(Diagnostic::unsupported(
                self.name,
                WasmUnsupported::LocalOutOfBounds,
            ));
        }
        if self.path == Reachability::Dead {
            return Ok(());
        }
        match self.local_base {
            Some(base) => self.register_local_access(operator, base.offset(local_index as u16)),
            // The bound above keeps the local index within the local count, a u16.
            None => self.frame_local_access(operator, local_index as u16),
        }
    }

    /// A read or a write of the register local `local`: a write stores the operand stack's top,
    /// and a read leaves the local as an alias of its register.
    fn register_local_access(
        &mut self,
        operator: &Operator<'_>,
        local: Register,
    ) -> Result<(), Diagnostic> {
        if !matches!(operator, Operator::LocalGet { .. }) {
            self.store_register_local(local)?;
        }
        if !matches!(operator, Operator::LocalSet { .. }) {
            self.push_alias(Alias::Local(local))?;
        }
        Ok(())
    }

    /// A read or a write of the frame slot `slot`.
    fn frame_local_access(&mut self, operator: &Operator<'_>, slot: u16) -> Result<(), Diagnostic> {
        let emission = match operator {
            Operator::LocalGet { .. } => wasm_emit::load_local(self.push()?, slot),
            Operator::LocalSet { .. } => wasm_emit::store_local(self.pop()?, slot),
            Operator::LocalTee { .. } => {
                let register = self.pop()?;
                self.push()?;
                wasm_emit::store_local(register, slot)
            }
            _ => unreachable!(),
        };
        self.emit_emission(emission)
    }

    /// A direct or a tail call of the function at `function_index`.
    fn call_operator(&mut self, function_index: u32, tail: bool) -> Result<(), Diagnostic> {
        let signature = self
            .signatures
            .get(function_index as usize)
            .ok_or_else(|| Diagnostic::unsupported(self.name, WasmUnsupported::CallTargetOutOfBounds))?;
        let params = u16::try_from(signature.params.len())
            .map_err(|_| Diagnostic::unsupported(self.name, WasmUnsupported::TooManyCallParameters))?;
        let results = u16::try_from(signature.results.len())
            .map_err(|_| Diagnostic::unsupported(self.name, WasmUnsupported::TooManyCallResults))?;
        if self.path == Reachability::Dead {
            return Ok(());
        }
        let target = self.call_target(function_index)?;
        self.emit_wasm_call(params, results, target, tail)
    }

    /// The target of a call to `function_index`: its known body, or a reference loaded from the
    /// instance for an imported function.
    fn call_target(&mut self, function_index: u32) -> Result<WasmCallTarget, Diagnostic> {
        match self.signatures.defined_index(function_index) {
            Some(index) => Ok(WasmCallTarget::Known(u16::try_from(index).map_err(
                |_| {
                    Diagnostic::unsupported(
                        self.name,
                        WasmUnsupported::CallTargetLayoutOverflow,
                    )
                },
            )?)),
            None => {
                let reference = self.push()?;
                self.emit_emission(wasm_emit::ref_func(reference, function_index))?;
                // The imported target is scratch, outside the argument window.
                self.depth -= 1;
                Ok(WasmCallTarget::Reference(reference))
            }
        }
    }
}
