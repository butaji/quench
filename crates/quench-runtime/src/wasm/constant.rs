//! One initializer expression, evaluated against static or instance global facts.

use crate::wasm::unsupported::WasmUnsupported;
use super::integer::{I32BinaryOperator, I64BinaryOperator};
use super::{WasmGlobal, WasmGlobalInitializer, WasmType, WasmValue};
use crate::{Diagnostic, Engine};
use std::rc::Rc;
use wasmparser::{BinaryReaderError, Operator};

#[derive(Clone, Debug, PartialEq, Eq)]
enum ConstantOperator {
    Value(WasmValue),
    Null(wasmparser::HeapType),
    Global(u32),
    Function(u32),
    I31,
    ExternalConversion(super::reference::ExternalConversion),
    Struct {
        index: u32,
        mode: super::gc::StructConstruction,
    },
    Array {
        index: u32,
        mode: ArrayConstructor,
    },
    I32(I32BinaryOperator),
    I64(I64BinaryOperator),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ArrayConstructor {
    Repeated,
    Default,
    Fixed(u32),
}

pub(crate) enum WasmArrayInitializer<'a> {
    Repeated { count: u32, value: WasmValue },
    Default(u32),
    Fixed(&'a [WasmValue]),
}

pub(crate) enum WasmInitializerEffect<'a> {
    ExternalConversion {
        conversion: super::reference::ExternalConversion,
        value: WasmValue,
    },
    Global(u32),
    Function(u32),
    Array {
        index: u32,
        initialization: WasmArrayInitializer<'a>,
    },
    Struct {
        index: u32,
        fields: Option<&'a [WasmValue]>,
        descriptor: Option<WasmValue>,
    },
}

/// The declaration's result contract and admitted initializer operations.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WasmConstantExpression {
    expected: WasmType,
    representation: ConstantExpression,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum ConstantExpression {
    Known(WasmValue),
    Dependent { operators: Rc<[ConstantOperator]> },
}

impl From<WasmValue> for WasmConstantExpression {
    fn from(value: WasmValue) -> Self {
        Self {
            expected: value.ty(),
            representation: ConstantExpression::Known(value),
        }
    }
}

impl From<u32> for WasmConstantExpression {
    fn from(value: u32) -> Self {
        WasmValue::I32(value as i32).into()
    }
}

impl WasmGlobal {
    /// The same i32 in every instance, with no import or initializer to run.
    pub(crate) fn immutable_i32(&self) -> Option<i32> {
        match &self.initial {
            WasmGlobalInitializer::Expression(expr) if !self.mutable => expr.known_i32(),
            _ => None,
        }
    }
}

impl WasmConstantExpression {
    pub(super) fn known_offset(&self) -> Option<u32> {
        self.known_i32().map(|value| value as u32)
    }

    fn known_i32(&self) -> Option<i32> {
        match self.representation {
            ConstantExpression::Known(WasmValue::I32(value)) => Some(value),
            _ => None,
        }
    }

    pub fn value_type(&self) -> WasmType {
        self.expected
    }

    pub(crate) fn evaluate(
        &self,
        name: &str,
        declarations: Option<&super::WasmTypes>,
        mut dependency: impl FnMut(WasmInitializerEffect<'_>) -> Result<WasmValue, Diagnostic>,
    ) -> Result<WasmValue, Diagnostic> {
        let operators = match &self.representation {
            ConstantExpression::Known(value) => return Ok(*value),
            ConstantExpression::Dependent { operators } => operators,
        };
        let stack = run_operators(operators, name, declarations, &mut dependency)?;
        // Lowering proved the expression leaves one value of the declared type.
        debug_assert!(leaves_one_of(&stack, self.expected));
        Ok(stack[0])
    }
}

/// The stack a constant expression's operators leave.
fn run_operators<D>(
    operators: &[ConstantOperator],
    name: &str,
    declarations: Option<&super::WasmTypes>,
    dependency: &mut D,
) -> Result<Vec<WasmValue>, Diagnostic>
where
    D: FnMut(WasmInitializerEffect<'_>) -> Result<WasmValue, Diagnostic>,
{
    let mut stack = Vec::new();
    for operator in operators {
        let value = operator_value(operator, name, declarations, &mut stack, dependency)?;
        stack.push(value);
    }
    Ok(stack)
}

/// Whether a constant expression's stack is the one value of type `expected` it must leave.
fn leaves_one_of(stack: &[WasmValue], expected: WasmType) -> bool {
    matches!(stack, [value] if value.fits_type(expected))
}

/// The value one operator of a constant expression produces, popping its operands off the stack.
fn operator_value<D>(
    operator: &ConstantOperator,
    name: &str,
    declarations: Option<&super::WasmTypes>,
    stack: &mut Vec<WasmValue>,
    dependency: &mut D,
) -> Result<WasmValue, Diagnostic>
where
    D: FnMut(WasmInitializerEffect<'_>) -> Result<WasmValue, Diagnostic>,
{
    match *operator {
        ConstantOperator::Value(value) => Ok(value),
        ConstantOperator::Null(heap) => null_value(heap, name, declarations),
        ConstantOperator::Array { index, mode } => {
            array_value(index, mode, name, declarations, stack, dependency)
        }
        ConstantOperator::Struct { index, mode } => {
            struct_value(index, mode, name, declarations, stack, dependency)
        }
        ConstantOperator::Global(index) => dependency(WasmInitializerEffect::Global(index)),
        ConstantOperator::Function(index) => dependency(WasmInitializerEffect::Function(index)),
        ConstantOperator::ExternalConversion(conversion) => {
            let value = stack
                .pop()
                .expect("validated: conversion initializer operand");
            dependency(WasmInitializerEffect::ExternalConversion { conversion, value })
        }
        ConstantOperator::I31 => {
            let value = stack.pop().expect("validated: i31 operand");
            super::i31::I31Operator::New
                .apply(value)
                .map_err(|_| Diagnostic::unsupported(name, WasmUnsupported::InvalidI31Initializer))
        }
        ConstantOperator::I32(_) | ConstantOperator::I64(_) => binary_value(operator, name, stack),
    }
}

/// The default of a null reference's declared result type.
fn null_value(
    heap: wasmparser::HeapType,
    name: &str,
    declarations: Option<&super::WasmTypes>,
) -> Result<WasmValue, Diagnostic> {
    // The validator checks the null heap type.
    let reference = wasmparser::RefType::new(true, heap).expect("validated: null heap type");
    let ty = wasmparser::ValType::Ref(reference);
    let ty = match declarations {
        Some(owner) => owner.callable_value_type(ty),
        None => WasmType::from_wasm(ty),
    }
    .ok_or_else(|| {
        Diagnostic::unsupported(name, WasmUnsupported::NullInitializerOwner)
    })?;
    ty.default_value()
        .ok_or_else(|| Diagnostic::unsupported(name, WasmUnsupported::InvalidNullResultContract))
}

/// The operands an array constructor consumes, and the stack height its result replaces.
fn array_initialization(
    mode: ArrayConstructor,
    stack: &mut Vec<WasmValue>,
) -> (usize, WasmArrayInitializer<'_>) {
    match mode {
        ArrayConstructor::Fixed(count) => {
            let base = stack
                .len()
                .checked_sub(count as usize)
                .expect("validated: array initializer operands");
            (base, WasmArrayInitializer::Fixed(&stack[base..]))
        }
        ArrayConstructor::Default => {
            let count = pop_array_length(stack);
            (stack.len(), WasmArrayInitializer::Default(count))
        }
        ArrayConstructor::Repeated => {
            let count = pop_array_length(stack);
            let value = stack.pop().expect("validated: repeated array value");
            (stack.len(), WasmArrayInitializer::Repeated { count, value })
        }
    }
}

/// The length operand of an array constructor, popped off the stack.
fn pop_array_length(stack: &mut Vec<WasmValue>) -> u32 {
    let Some(WasmValue::I32(count)) = stack.pop() else {
        unreachable!("validated: array initializer length is i32")
    };
    count as u32
}

fn array_value<D>(
    index: u32,
    mode: ArrayConstructor,
    name: &str,
    declarations: Option<&super::WasmTypes>,
    stack: &mut Vec<WasmValue>,
    dependency: &mut D,
) -> Result<WasmValue, Diagnostic>
where
    D: FnMut(WasmInitializerEffect<'_>) -> Result<WasmValue, Diagnostic>,
{
    let owner = declarations.ok_or_else(|| {
        Diagnostic::unsupported(name, WasmUnsupported::ArrayInitializerOwner)
    })?;
    owner.array_field(index).ok_or_else(|| {
        Diagnostic::unsupported(name, WasmUnsupported::InvalidArrayInitializer)
    })?;
    let (base, initialization) = array_initialization(mode, stack);
    let result = dependency(WasmInitializerEffect::Array {
        index,
        initialization,
    })?;
    stack.truncate(base);
    Ok(result)
}

fn struct_value<D>(
    index: u32,
    mode: super::gc::StructConstruction,
    name: &str,
    declarations: Option<&super::WasmTypes>,
    stack: &mut Vec<WasmValue>,
    dependency: &mut D,
) -> Result<WasmValue, Diagnostic>
where
    D: FnMut(WasmInitializerEffect<'_>) -> Result<WasmValue, Diagnostic>,
{
    let owner = declarations.ok_or_else(|| {
        Diagnostic::unsupported(name, WasmUnsupported::StructInitializerOwner)
    })?;
    let fields = owner.struct_fields(index).ok_or_else(|| {
        Diagnostic::unsupported(name, WasmUnsupported::InvalidStructInitializer)
    })?;
    let descriptor = mode.described().then(|| {
        stack
            .pop()
            .expect("validated: descriptor initializer operand")
    });
    let base = stack
        .len()
        .checked_sub(if mode.defaulted() { 0 } else { fields.len() })
        .expect("validated: struct initializer operands");
    let result = dependency(WasmInitializerEffect::Struct {
        index,
        fields: if mode.defaulted() {
            None
        } else {
            Some(&stack[base..])
        },
        descriptor,
    })?;
    stack.truncate(base);
    Ok(result)
}

/// The binary operator of two popped operands, applied in stack order.
fn binary_value(
    operator: &ConstantOperator,
    name: &str,
    stack: &mut Vec<WasmValue>,
) -> Result<WasmValue, Diagnostic> {
    let right = stack.pop().expect("validated: binary constant operands");
    let left = stack.pop().expect("validated: binary constant operands");
    let value = match (operator, left, right) {
        (ConstantOperator::I32(op), WasmValue::I32(left), WasmValue::I32(right)) => {
            op.evaluate(left, right).map(WasmValue::I32)
        }
        (ConstantOperator::I64(op), WasmValue::I64(left), WasmValue::I64(right)) => {
            op.evaluate(left, right)
        }
        _ => unreachable!("validated: constant operands match the operator"),
    };
    value.map_err(|trap| Diagnostic::unsupported(name, WasmUnsupported::Foreign(trap.to_string())))
}

impl Engine {
    /// Admit supported operators once; immutable dependencies remain symbolic.
    pub fn lower_wasm_constant_expression<'a>(
        name: &str,
        expected: WasmType,
        globals: &[WasmGlobal],
        operators: impl IntoIterator<Item = Result<Operator<'a>, BinaryReaderError>>,
    ) -> Result<WasmConstantExpression, Diagnostic> {
        let mut admitted = Vec::new();
        let mut operators = operators.into_iter();
        while let Some(operator) = operators.next() {
            let operator =
                operator.map_err(|error| Diagnostic::unsupported(name, WasmUnsupported::Foreign(error.to_string())))?;
            if let Operator::End = operator {
                if operators.next().is_some() {
                    return Err(Diagnostic::unsupported(
                        name,
                        WasmUnsupported::OperatorsAfterConstantEnd,
                    ));
                }
                return finish_expression(name, expected, admitted);
            }
            admitted.push(admit_operator(name, globals, &operator)?);
        }
        Err(Diagnostic::unsupported(
            name,
            WasmUnsupported::MissingConstantEnd,
        ))
    }
}

/// Seals the admitted operators: a static expression evaluates now, a dependent one keeps them.
fn finish_expression(
    name: &str,
    expected: WasmType,
    admitted: Vec<ConstantOperator>,
) -> Result<WasmConstantExpression, Diagnostic> {
    let dependent = admitted.iter().any(|operator| {
        matches!(
            operator,
            ConstantOperator::Global(_)
                | ConstantOperator::ExternalConversion(_)
                | ConstantOperator::Array { .. }
                | ConstantOperator::Struct { .. }
                | ConstantOperator::Function(_)
                | ConstantOperator::Null(_)
        )
    });
    if dependent {
        return Ok(WasmConstantExpression {
            expected,
            representation: ConstantExpression::Dependent {
                operators: admitted.into(),
            },
        });
    }
    fold_static(name, expected, &admitted)
}

/// A static expression's value: folding is where its result is proved, so anything but one value
/// of the declared type is an invalid module.
fn fold_static(
    name: &str,
    expected: WasmType,
    operators: &[ConstantOperator],
) -> Result<WasmConstantExpression, Diagnostic> {
    let stack = run_operators(operators, name, None, &mut |_| {
        unreachable!("static initializer has no instance dependencies")
    })?;
    if !leaves_one_of(&stack, expected) {
        return Err(Diagnostic::unsupported(name, WasmUnsupported::InitializerOfAnotherType));
    }
    Ok(WasmConstantExpression {
        expected,
        representation: ConstantExpression::Known(stack[0]),
    })
}

fn admit_operator(
    name: &str,
    globals: &[WasmGlobal],
    operator: &Operator<'_>,
) -> Result<ConstantOperator, Diagnostic> {
    if let Some(admitted) = value_or_reference(operator).or_else(|| literal(operator)) {
        return Ok(admitted);
    }
    match *operator {
        Operator::GlobalGet { global_index } => global_dependency(name, globals, global_index),
        _ => binary_operator(name, operator),
    }
}

/// The gc, reference and conversion operators a constant expression admits.
fn value_or_reference(operator: &Operator<'_>) -> Option<ConstantOperator> {
    Some(match *operator {
        Operator::RefI31 => ConstantOperator::I31,
        Operator::ArrayNew { array_type_index } => ConstantOperator::Array {
            index: array_type_index,
            mode: ArrayConstructor::Repeated,
        },
        Operator::ArrayNewDefault { array_type_index } => ConstantOperator::Array {
            index: array_type_index,
            mode: ArrayConstructor::Default,
        },
        Operator::ArrayNewFixed {
            array_type_index,
            array_size,
        } => ConstantOperator::Array {
            index: array_type_index,
            mode: ArrayConstructor::Fixed(array_size),
        },
        Operator::AnyConvertExtern => {
            ConstantOperator::ExternalConversion(super::reference::ExternalConversion::Internalize)
        }
        Operator::ExternConvertAny => {
            ConstantOperator::ExternalConversion(super::reference::ExternalConversion::Externalize)
        }
        Operator::RefNull { hty } => ConstantOperator::Null(hty),
        Operator::RefFunc { function_index } => ConstantOperator::Function(function_index),
        _ => {
            let (index, mode) = super::gc::StructConstruction::from_operator(operator)?;
            ConstantOperator::Struct { index, mode }
        }
    })
}

/// The literal constants: integers, floats and vectors.
fn literal(operator: &Operator<'_>) -> Option<ConstantOperator> {
    Some(ConstantOperator::Value(match *operator {
        Operator::I32Const { value } => WasmValue::I32(value),
        Operator::I64Const { value } => WasmValue::I64(value),
        Operator::V128Const { value } => WasmValue::V128(u128::from_le_bytes(*value.bytes())),
        Operator::F32Const { value } => WasmValue::F32(value.bits()),
        Operator::F64Const { value } => WasmValue::F64(value.bits()),
        _ => return None,
    }))
}

/// A global read: its value when it is an immutable known constant, else a dependency.
fn global_dependency(
    name: &str,
    globals: &[WasmGlobal],
    global_index: u32,
) -> Result<ConstantOperator, Diagnostic> {
    let global = globals
        .get(global_index as usize)
        .filter(|global| !global.mutable)
        .ok_or_else(|| Diagnostic::unsupported(name, WasmUnsupported::InvalidConstantGlobalDependency))?;
    Ok(match &global.initial {
        WasmGlobalInitializer::Expression(WasmConstantExpression {
            representation: ConstantExpression::Known(value),
            expected: ty,
        }) if !ty.requires_declarations() => ConstantOperator::Value(*value),
        _ => ConstantOperator::Global(global_index),
    })
}

/// The integer binary operators a constant expression admits.
fn binary_operator(name: &str, operator: &Operator<'_>) -> Result<ConstantOperator, Diagnostic> {
    if let Some(op) =
        I32BinaryOperator::from_wasm(operator).filter(|op| op.allowed_in_constant_expression())
    {
        Ok(ConstantOperator::I32(op))
    } else if let Some(op) =
        I64BinaryOperator::from_wasm(operator).filter(|op| op.allowed_in_constant_expression())
    {
        Ok(ConstantOperator::I64(op))
    } else {
        Err(Diagnostic::unsupported(
            name,
            WasmUnsupported::UnsupportedConstantOperator,
        ))
    }
}

#[cfg(test)]
mod tests;
