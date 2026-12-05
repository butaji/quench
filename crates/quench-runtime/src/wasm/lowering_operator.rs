//! Lowering of Wasm operators: the dispatch over each operator family, and its numeric forms.

use super::*;

/// How a scalar numeric operator lowers: i32 binary operators name their own
/// opcode; the remaining families carry their operator as a selector.
enum NumericLowering {
    I32Binary(I32BinaryOperator),
    Selector(SelectorFamily, u32),
}

fn numeric_operator(operator: &Operator<'_>) -> Option<NumericLowering> {
    I32BinaryOperator::from_wasm(operator)
        .map(NumericLowering::I32Binary)
        .or_else(|| {
            selector_numeric_operator(operator)
                .map(|(op, selector)| NumericLowering::Selector(op, selector))
        })
}

fn selector_numeric_operator(operator: &Operator<'_>) -> Option<(SelectorFamily, u32)> {
    I32UnaryOperator::from_wasm(operator)
        .map(|op| (SelectorFamily::I32Unary, op as u32))
        .or_else(|| {
            I64BinaryOperator::from_wasm(operator).map(|op| (SelectorFamily::I64Binary, op as u32))
        })
        .or_else(|| {
            I64UnaryOperator::from_wasm(operator).map(|op| (SelectorFamily::I64Unary, op as u32))
        })
        .or_else(|| {
            ScalarConversionOperator::from_wasm(operator)
                .map(|op| (SelectorFamily::ScalarConvert, op as u32))
        })
        .or_else(|| {
            F32BinaryOperator::from_wasm(operator).map(|op| (SelectorFamily::F32Binary, op as u32))
        })
        .or_else(|| {
            F32UnaryOperator::from_wasm(operator).map(|op| (SelectorFamily::F32Unary, op as u32))
        })
        .or_else(|| {
            F64BinaryOperator::from_wasm(operator).map(|op| (SelectorFamily::F64Binary, op as u32))
        })
        .or_else(|| {
            F64UnaryOperator::from_wasm(operator).map(|op| (SelectorFamily::F64Unary, op as u32))
        })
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
        if self.element_operator(&operator)? {
            return Ok(());
        }
        if self.table_operator(&operator)? {
            return Ok(());
        }
        if self.gc_operator(&operator)?
            || self.reference_operator(&operator)?
            || self.wide_integer_operator(&operator)?
            || self.memory_operator(&operator)?
            || self.simd_operator(&operator)?
        {
            return Ok(());
        }
        if let Some(op) = i31::I31Operator::from_wasm(&operator) {
            if self.path == Reachability::Live {
                let input = self.pop()?;
                let result = self.push()?;
                self.emit_emission(wasm_emit::i31_operation(result, input, op))?;
            }
            return Ok(());
        }
        if let Some(numeric) = numeric_operator(&operator) {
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
                let position = self.pop_position()?;
                self.take_alias(position);
                let left = self.pop()?;
                let result = self.push()?;
                self.emit_emission(wasm_emit::i64_binary_immediate(
                    result, left, value, selector,
                ))?;
                self.produced(result);
                return Ok(());
            }
            let right = if family.takes_right() { self.pop()? } else { 0 };
            let left = self.pop()?;
            let result = self.push()?;
            self.emit_emission(family.emit(result, left, right, selector))?;
            self.produced(result);
            return Ok(());
        }
        match operator {
            Operator::I32Const { value } => {
                if self.path == Reachability::Live {
                    self.push_alias(Alias::I32(value))?;
                }
                Ok(())
            }
            Operator::I64Const { value } if i16::try_from(value).is_ok() => {
                if self.path == Reachability::Live {
                    self.push_alias(Alias::I64(value as i16))?;
                }
                Ok(())
            }
            Operator::I64Const { .. }
            | Operator::F32Const { .. }
            | Operator::F64Const { .. }
            | Operator::V128Const { .. } => {
                if self.path == Reachability::Dead {
                    return Ok(());
                }
                let result = self.push()?;
                let value = match operator {
                    Operator::I64Const { value } => WasmValue::I64(value),
                    Operator::F32Const { value } => WasmValue::F32(value.bits()),
                    Operator::F64Const { value } => WasmValue::F64(value.bits()),
                    Operator::V128Const { value } => {
                        WasmValue::V128(u128::from_le_bytes(*value.bytes()))
                    }
                    _ => unreachable!(),
                };
                self.load_scalar(result, value)
            }
            Operator::GlobalGet { global_index } | Operator::GlobalSet { global_index } => {
                self.global_get_or_set(global_index, matches!(operator, Operator::GlobalSet { .. }))
            }
            Operator::LocalGet { local_index }
            | Operator::LocalSet { local_index }
            | Operator::LocalTee { local_index } => {
                if local_index >= u32::from(self.locals) {
                    return Err(Diagnostic::unsupported(
                        self.name,
                        "Wasm local out of bounds",
                    ));
                }
                if self.path == Reachability::Dead {
                    return Ok(());
                }
                if let Some(base) = self.local_base {
                    let local = base + local_index as Register;
                    if !matches!(operator, Operator::LocalGet { .. }) {
                        self.store_register_local(local)?;
                    }
                    if !matches!(operator, Operator::LocalSet { .. }) {
                        self.push_alias(Alias::Local(local))?;
                    }
                    return Ok(());
                }
                // The bound above keeps the local index within the local count, a u16.
                let slot = local_index as u16;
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
            Operator::Call { function_index } | Operator::ReturnCall { function_index } => {
                let signature = self
                    .signatures
                    .get(function_index as usize)
                    .ok_or_else(|| {
                        Diagnostic::unsupported(self.name, "Wasm call target out of bounds")
                    })?;
                let params = u16::try_from(signature.params.len()).map_err(|_| {
                    Diagnostic::unsupported(self.name, "too many Wasm call parameters")
                })?;
                let results = u16::try_from(signature.results.len()).map_err(|_| {
                    Diagnostic::unsupported(self.name, "too many Wasm call results")
                })?;
                if self.path == Reachability::Dead {
                    return Ok(());
                }
                let target = match self.signatures.defined_index(function_index) {
                    Some(index) => WasmCallTarget::Known(u16::try_from(index).map_err(|_| {
                        Diagnostic::unsupported(
                            self.name,
                            "Wasm call target exceeds function index layout",
                        )
                    })?),
                    None => {
                        let reference = self.push()?;
                        self.emit_emission(wasm_emit::ref_func(reference, function_index))?;
                        // The imported target is scratch, outside the argument window.
                        self.depth -= 1;
                        WasmCallTarget::Reference(reference)
                    }
                };
                self.emit_wasm_call(
                    params,
                    results,
                    target,
                    matches!(operator, Operator::ReturnCall { .. }),
                )
            }
            Operator::Drop if self.path == Reachability::Live => self.pop().map(drop),
            Operator::Drop => Ok(()),
            Operator::Nop => Ok(()),
            operator => Err(Diagnostic::unsupported(
                self.name,
                format!("unsupported shared Wasm operator: {operator:?}"),
            )),
        }
    }
}
