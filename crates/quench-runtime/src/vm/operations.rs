use super::*;
use crate::value::NumericPair;
use oxc_ast::ast::{BinaryOperator, UnaryOperator};

mod number_operators;
mod primitive_comparison;
#[quench_macros::test_visible]
pub(super) use number_operators::immediate_number_pair;
pub use number_operators::static_number_binary;
use number_operators::*;
mod number_rows;
pub use number_rows::*;

mod bigint_operations;
mod binary_operators;
mod equality_comparisons;
mod list_creation;
mod native_calls;
mod native_table;
mod string_relations;

// The operator codes the shared rows name (`number_rows::binary_operator`, `unary_operator`) are the parser's.
const _: () = assert!(
    binary_operator::Equality == BinaryOperator::Equality as u32
        && binary_operator::Inequality == BinaryOperator::Inequality as u32
        && binary_operator::StrictEquality == BinaryOperator::StrictEquality as u32
        && binary_operator::StrictInequality == BinaryOperator::StrictInequality as u32
        && binary_operator::LessThan == BinaryOperator::LessThan as u32
        && binary_operator::LessEqualThan == BinaryOperator::LessEqualThan as u32
        && binary_operator::GreaterThan == BinaryOperator::GreaterThan as u32
        && binary_operator::GreaterEqualThan == BinaryOperator::GreaterEqualThan as u32
        && binary_operator::Addition == BinaryOperator::Addition as u32
        && binary_operator::Subtraction == BinaryOperator::Subtraction as u32
        && binary_operator::Multiplication == BinaryOperator::Multiplication as u32
        && binary_operator::Division == BinaryOperator::Division as u32
        && binary_operator::Remainder == BinaryOperator::Remainder as u32
        && binary_operator::Exponential == BinaryOperator::Exponential as u32
        && binary_operator::ShiftLeft == BinaryOperator::ShiftLeft as u32
        && binary_operator::ShiftRight == BinaryOperator::ShiftRight as u32
        && binary_operator::ShiftRightZeroFill == BinaryOperator::ShiftRightZeroFill as u32
        && binary_operator::BitwiseOR == BinaryOperator::BitwiseOR as u32
        && binary_operator::BitwiseXOR == BinaryOperator::BitwiseXOR as u32
        && binary_operator::BitwiseAnd == BinaryOperator::BitwiseAnd as u32
        && binary_operator::In == BinaryOperator::In as u32
        && binary_operator::Instanceof == BinaryOperator::Instanceof as u32
);
const _: () = assert!(
    unary_operator::UnaryPlus == UnaryOperator::UnaryPlus as u32
        && unary_operator::UnaryNegation == UnaryOperator::UnaryNegation as u32
        && unary_operator::LogicalNot == UnaryOperator::LogicalNot as u32
        && unary_operator::BitwiseNot == UnaryOperator::BitwiseNot as u32
        && unary_operator::Typeof == UnaryOperator::Typeof as u32
        && unary_operator::Void == UnaryOperator::Void as u32
        && unary_operator::Delete == UnaryOperator::Delete as u32
);

/// Shared Number/BigInt content mismatch diagnostic.
pub(super) const MIXED_BIGINT_TYPES: &str =
    "Cannot mix BigInt and other types, use explicit conversions";

#[quench_macros::test_visible]
pub(super) enum ArrayLikeElementKind {
    Any,
    PropertyKey,
}

/// The comparison operators occupy the binary operator discriminants up to this one.
pub const LAST_COMPARISON_OPERATOR: u32 = BinaryOperator::GreaterEqualThan as u32;

macro_rules! number_arithmetic_operators {
    ($($operation:ident => $operator:ident, $stage_method:ident, $specialized_instruction:ident, $symbol:tt, $float:ident, $checked:ident, $overflow:ident;)+) => {
        impl NumberArithmetic {
            /// The Number arithmetic operation the decoded instruction denotes: the `Arithmetic`
            // HAND-WRITTEN [Operation Number]
            // Why: checks that the decoded instruction is a Number arithmetic row by matching its staged variant.
            // Delete by: a row query on the staged Number row returns the operator directly, replacing this variant match.
            /// of `Operation::Number`, which `Binary` decodes its arithmetic operators to
            /// (`staged::numeric::binary_operation`). No record of another opcode denotes one.
            // HAND-WRITTEN [Operation Number]
            // Why: matches the same staged Number row again to pull the bitwise operator out, a second dispatch.
            // Delete by: the staged Number row yields the operator as one row query, so both matches collapse into it.
            pub(crate) fn from_instruction(
                instruction: crate::bytecode::WideInstruction,
            ) -> Option<Self> {
                match crate::staged::Operation::<u64, ()>::of(instruction)? {
                    crate::staged::Operation::Number(
                        crate::staged::NumberOperation::Arithmetic(crate::staged::numeric::ArithmeticOperation {
                            operation,
                            ..
                        }),
                    ) => Some(operation),
                    _ => None,
                }
            }

            /// `from_instruction` of an opcode and its operator field, for a caller that holds
            /// the opcode but no record: the record is built with the operator in its immediate.
            pub fn from_js_instruction(instruction: Op, operator: u32) -> Option<Self> {
                Self::from_instruction(crate::bytecode::WideInstruction::new(
                    instruction,
                    0,
                    0,
                    0,
                    operator,
                ))
            }
        }
    };
}
number_arithmetic_rows!(number_arithmetic_operators);

impl NumberArithmetic {
    /// For signed-int32 inputs, addition and subtraction are exact binary64
    /// integers; a following ToInt32 therefore keeps their wrapping low bits.
    /// Multiplication can round before ToInt32 and does not have this law.
    pub const fn int32_projection_is_wrapping(self) -> bool {
        matches!(self, Self::Add | Self::Subtract)
    }
}

#[cfg(any(test, feature = "test-support"))]
/// Whether swapping two already-evaluated operands preserves the canonical Number
/// result. This is not a law for evaluating/coercing guest operands or string addition.
#[inline(always)]
pub fn number_result_is_commutative(operator: u32) -> bool {
    matches!(
        NumberArithmetic::from_operator(operator),
        Some(NumberArithmetic::Add | NumberArithmetic::Multiply)
    )
}

/// Sign of a non-overflowing zero product: at least one factor is zero, so
/// the result is -0 exactly when either factor is negative. The caller must
/// establish zero before interpreting this predicate; views supply primitives.
macro_rules! int32_zero_product_sign {
    ($left:expr, $right:expr, $or:expr, $negative:expr) => {{
        let signs = ($or)($left, $right);
        ($negative)(signs)
    }};
}

macro_rules! number_unary_operators {
    ($($operation:ident => $operator:ident, $stage_method:ident;)+) => {
        impl NumberUnary {
            #[inline(always)]
            pub(super) fn from_operator(operator: u32) -> Option<Self> {
                $(
                    if operator == UnaryOperator::$operator as u32 {
                        return Some(Self::$operation);
                    }
                )+
                None
            }

            /// The side-effect-free Number unary operation denoted by JavaScript bytecode.
            /// Other unary operators still require their normal coercion and effect paths.
            pub fn from_js_instruction(instruction: Op, operator: u32) -> Option<Self> {
                (instruction as u16 == crate::staged::UNARY_ROW)
                    .then(|| Self::from_operator(operator))
                    .flatten()
            }
        }
    };
}
number_unary_rows!(number_unary_operators);

/// `number_bitwise_rows` rows' operators: which binary operator denotes each operation.
macro_rules! number_bitwise_operators {
    ($($operation:ident => $operator:ident, $stage_method:ident, $symbol:literal;)+) => {
        impl NumberBitwise {
            /// `from_operator` of a decoded operator, as one match.
            #[inline(always)]
            pub(crate) fn from_binary_operator(operator: BinaryOperator) -> Option<Self> {
                match operator {
                    $(BinaryOperator::$operator => Some(Self::$operation),)+
                    _ => None,
                }
            }

            /// The signed int32 operation the decoded instruction denotes: the `Bitwise` of
            // HAND-WRITTEN [Operation Number]
            // Why: checks that the decoded instruction is a Number bitwise row by matching its staged variant.
            // Delete by: a row query on the staged Number row returns the bitwise operator directly, replacing this variant match.
            /// `Operation::Number`, which `Binary` decodes its bitwise operators to.
            // HAND-WRITTEN [Operation Number]
            // Why: matches the same staged Number row again to pull the bitwise operator out, a second dispatch.
            // Delete by: the staged Number row yields the operator as one row query, so both matches collapse into it.
            pub(crate) fn from_instruction(instruction: crate::bytecode::WideInstruction) -> Option<Self> {
                match crate::staged::Operation::<u64, ()>::of(instruction)? {
                    crate::staged::Operation::Number(crate::staged::NumberOperation::Bitwise(crate::staged::numeric::BitwiseOperation { operation, .. })) => Some(operation),
                    _ => None,
                }
            }

            /// `from_instruction` of an opcode and its operator field, for a caller that holds
            /// the opcode but no record.
            pub fn from_js_instruction(instruction: Op, operator: u32) -> Option<Self> {
                Self::from_instruction(crate::bytecode::WideInstruction::new(instruction, 0, 0, 0, operator))
            }
        }
    };
}
number_bitwise_rows!(number_bitwise_operators);

impl NumberBitwise {
    /// A nonzero effective zero-fill shift clears the sign bit. All other
    /// bitwise operations already return signed Word32 values.
    pub fn result_is_int32(self, right: Option<f64>) -> bool {
        self != Self::ShiftRightUnsigned
            || right.is_some_and(|right| {
                crate::value::number_to_u32(right) & crate::value::WORD32_SHIFT_MASK != 0
            })
    }
}

#[cfg(test)]
/// `OP` on two int32 operands when its Number result is again an int32 (no overflow, no
/// -0, no `>>>` past 2^31): the raw i32, so a fused second operator reads it without a tag
/// test. `None` leaves the case to `integer_operator`.
#[inline(always)]
pub(super) fn int32_operator<const OP: u32>(left: i32, right: i32) -> Option<i32> {
    match numeric_binary_operator(OP)? {
        BinaryOperator::Addition => left.checked_add(right),
        BinaryOperator::Subtraction => left.checked_sub(right),
        BinaryOperator::Multiplication => {
            let product = left.checked_mul(right)?;
            // 0 from a negative factor is -0, not an int32.
            (product != 0 || (left | right) >= 0).then_some(product)
        }
        operator => {
            let operation = NumberBitwise::from_binary_operator(operator)?;
            let bits = operation.apply(&mut I32BitwiseStage, left, right);
            (operation != NumberBitwise::ShiftRightUnsigned || bits >= 0).then_some(bits)
        }
    }
}

/// `operation` of int32 operands as a value: the int32 result as it is, but for a zero-fill
/// shift above `i32::MAX`, which is the Number of its unsigned bits.
#[inline(always)]
pub fn number_bitwise_result(operation: NumberBitwise, left: i32, right: i32) -> Value {
    let bits = operation.apply(&mut I32BitwiseStage, left, right);
    if operation.keeps_int32(bits) {
        Value::integer(bits)
    } else {
        Value::number(f64::from(bits as u32))
    }
}

#[inline(always)]
pub fn number_unary_result(operator: u32, value: f64) -> Option<f64> {
    Some(NumberUnary::from_operator(operator)?.apply(&mut NumberF64Stage, value))
}

#[inline(always)]
fn number_arithmetic_result(operation: NumberArithmetic, left: f64, right: f64) -> f64 {
    operation.apply(&mut NumberF64Stage, left, right)
}

/// Binary operator `op` of two integers where the integers alone decide its result: a
/// comparison's boolean through the shared relation definition, or the integer operators'
/// result (`numeric_integer_result`); `None` for any other operator and for a result the
/// integer case leaves to Numbers.
#[inline(always)]
pub fn integer_binary(op: u32, left: i32, right: i32) -> Option<Value> {
    if let Some(relation) = NumberRelation::from_operator(op) {
        return Some(if relation.apply(&mut PartialOrderStage, left, right) {
            Value::TRUE
        } else {
            Value::FALSE
        });
    }
    numeric_integer_result(numeric_binary_operator(op)?, left, right)
}

/// A comparison operator on two Numbers, comparing integers as integers, with the value path
/// that decided it; `None` for any other operator or value.
#[inline(always)]
pub fn number_relation(
    op: u32,
    left: Value,
    right: Value,
) -> Option<(bool, crate::profile::BinaryValuePath)> {
    if op > LAST_COMPARISON_OPERATOR {
        return None;
    }
    let pair = Value::numeric_pair(left, right);
    if let NumericPair::Ints(a, b) = pair {
        return Some((
            number_comparison(op, a, b),
            crate::profile::BinaryValuePath::IntegerFastPath,
        ));
    }
    // Equality, strict equality and the relational operators agree with IEEE 754
    // comparison on numbers: NaN is unordered and unequal, and -0 equals +0.
    let (a, b) = pair.as_doubles()?;
    Some((
        number_comparison(op, a, b),
        crate::profile::BinaryValuePath::NumberFastPath,
    ))
}

#[cfg(test)]
mod numeric_instruction_tests;

#[inline(always)]
fn numeric_integer_arithmetic_result(operation: NumberArithmetic, left: i32, right: i32) -> Value {
    match operation.apply(&mut CheckedInt32Stage, left, right) {
        Some(0)
            if operation == NumberArithmetic::Multiply
                && int32_zero_product_sign!(left, right, |l, r| l | r, |signs| signs < 0) =>
        {
            Value::number(-0.0)
        }
        Some(integer) => Value::integer(integer),
        None => Value::overflowed_integer(number_arithmetic_result(
            operation,
            f64::from(left),
            f64::from(right),
        )),
    }
}

#[cfg(test)]
mod integer_arithmetic_tests;

/// An arithmetic operator on two Numbers: `integer` when both are integers, else `number` on
/// their IEEE 754 values.
pub const ADDITION: u32 = BinaryOperator::Addition as u32;
pub const SUBTRACTION: u32 = BinaryOperator::Subtraction as u32;
pub const MULTIPLICATION: u32 = BinaryOperator::Multiplication as u32;
pub const DIVISION: u32 = BinaryOperator::Division as u32;

pub const REMAINDER: u32 = BinaryOperator::Remainder as u32;
pub const SHIFT_LEFT: u32 = BinaryOperator::ShiftLeft as u32;
pub const SHIFT_RIGHT: u32 = BinaryOperator::ShiftRight as u32;
pub const SHIFT_RIGHT_ZERO_FILL: u32 = BinaryOperator::ShiftRightZeroFill as u32;
pub const BITWISE_OR: u32 = BinaryOperator::BitwiseOR as u32;
pub const BITWISE_XOR: u32 = BinaryOperator::BitwiseXOR as u32;
pub const BITWISE_AND: u32 = BinaryOperator::BitwiseAnd as u32;

/// Operator `OP` on two Numbers through their double values, as ECMA-262 defines it (an
/// immediate primitive as its ToNumeric, `immediate_number_pair`); `None` for any other.
#[inline(always)]
pub fn number_value_operator<const OP: u32>(left: Value, right: Value) -> Option<Value> {
    let pair = Value::numeric_pair(left, right);
    if let Some(value) = bitwise_value_operator::<OP>(pair) {
        return Some(value);
    }
    let (left, right) = match pair.as_doubles() {
        Some(doubles) => doubles,
        None => immediate_number_pair(left, right)?,
    };
    number_operator::<OP>(left, right).map(Value::number)
}

#[quench_macros::test_visible]
/// Operator `OP` on two Number values, as `number_value_operator` computes it after reading
/// its operands' doubles; `None` for an operator that is not numeric.
#[inline(always)]
pub(super) fn number_operator<const OP: u32>(left: f64, right: f64) -> Option<f64> {
    Some(numeric_number_result(
        numeric_binary_operator(OP)?,
        left,
        right,
    ))
}

/// A bitwise operator `OP` of two Numbers, each taken to int32 from its own representation
/// (an integer as it is, a double by ToInt32), its result made as `number_bitwise_result`
/// makes it, without the round trip through doubles `numeric_number_result` takes. `None`
/// for any other operator, which folds away for a constant `OP`, and for other operands.
#[inline(always)]
fn bitwise_value_operator<const OP: u32>(pair: NumericPair) -> Option<Value> {
    let operation = NumberBitwise::from_binary_operator(numeric_binary_operator(OP)?)?;
    // An integer operand is its own ToInt32; a double is taken by `number_to_i32`. An int32
    // widened to a double is an integer again under `number_to_i32`, so `Numbers` agrees.
    let (left, right) = match pair {
        NumericPair::Ints(left, right) => (left, right),
        NumericPair::Numbers(left, right) => (
            crate::value::number_to_i32(left),
            crate::value::number_to_i32(right),
        ),
        NumericPair::Other => return None,
    };
    Some(number_bitwise_result(operation, left, right))
}

/// Integer operator `OP` (`numeric_integer_result`) when both operands are integers;
/// `None` otherwise, leaving other Numbers to `number_binary`.
#[inline(always)]
pub fn integer_operator<const OP: u32>(left: Value, right: Value) -> Option<Value> {
    // One operand at a time: each tag test needs a single scratch register, which keeps the
    // lane's integer handlers free of saved registers.
    let (left, right) = (left.as_int()?, right.as_int()?);
    numeric_integer_result(numeric_binary_operator(OP)?, left, right)
}

#[inline(always)]
fn number_arithmetic_values(
    operation: NumberArithmetic,
    pair: NumericPair,
) -> Option<(Value, crate::profile::BinaryValuePath)> {
    if operation != NumberArithmetic::Divide
        && let NumericPair::Ints(left, right) = pair
    {
        let value = numeric_integer_arithmetic_result(operation, left, right);
        return Some((value, crate::profile::BinaryValuePath::IntegerFastPath));
    }
    let (left, right) = pair.as_doubles()?;
    Some((
        Value::number(number_arithmetic_result(operation, left, right)),
        crate::profile::BinaryValuePath::NumberFastPath,
    ))
}

#[inline(always)]
fn numeric_integer_result(operator: BinaryOperator, left: i32, right: i32) -> Option<Value> {
    Some(match operator {
        BinaryOperator::Addition => {
            numeric_integer_arithmetic_result(NumberArithmetic::Add, left, right)
        }
        BinaryOperator::Subtraction => {
            numeric_integer_arithmetic_result(NumberArithmetic::Subtract, left, right)
        }
        BinaryOperator::Multiplication => {
            numeric_integer_arithmetic_result(NumberArithmetic::Multiply, left, right)
        }
        // The Number operations' own values: `Value::number` makes an integral quotient or remainder the
        // integer it is, and -0 the double it is.
        BinaryOperator::Division => Value::number(number_arithmetic_result(
            NumberArithmetic::Divide,
            f64::from(left),
            f64::from(right),
        )),
        BinaryOperator::Remainder => Value::number(remainder(f64::from(left), f64::from(right))),
        BinaryOperator::Exponential => return None,
        operator => number_bitwise_result(
            NumberBitwise::from_binary_operator(operator)
                .expect("numeric operator table only contains numeric operators"),
            left,
            right,
        ),
    })
}

#[derive(Clone, Copy)]
#[repr(u32)]
pub(super) enum RelationalOperator {
    LessThan = BinaryOperator::LessThan as u32,
    LessEqual = BinaryOperator::LessEqualThan as u32,
    GreaterThan = BinaryOperator::GreaterThan as u32,
    GreaterEqual = BinaryOperator::GreaterEqualThan as u32,
}

impl RelationalOperator {
    pub(super) fn from_immediate(immediate: u32) -> Option<Self> {
        Some(match immediate {
            value if value == Self::LessThan as u32 => Self::LessThan,
            value if value == Self::LessEqual as u32 => Self::LessEqual,
            value if value == Self::GreaterThan as u32 => Self::GreaterThan,
            value if value == Self::GreaterEqual as u32 => Self::GreaterEqual,
            _ => return None,
        })
    }

    pub(super) fn matches(self, ordering: std::cmp::Ordering) -> bool {
        use std::cmp::Ordering::{Equal, Greater, Less};
        matches!(
            (self, ordering),
            (Self::LessThan, Less)
                | (Self::LessEqual, Less | Equal)
                | (Self::GreaterThan, Greater)
                | (Self::GreaterEqual, Greater | Equal)
        )
    }

    #[inline(always)]
    fn compare_numbers(self, left: f64, right: f64) -> bool {
        left.partial_cmp(&right)
            .is_some_and(|ordering| self.matches(ordering))
    }
}

pub(super) enum OperandCoercion {
    PrimitiveDefault,
    PrimitiveNumber,
    Numeric,
}

impl Vm {
    /// The natives no family above claims, by kind.
    fn call_native_table(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            Native::String => {
                let argument = self.string_constructor_argument(args);
                let text = match self.heap.symbol_data(argument) {
                    Some(symbol) => symbol_descriptive_text(symbol.as_deref()),
                    None => self.coerce_js_string(p, argument)?,
                };
                Ok(self.heap.alloc_string(text))
            }
            _ => self.call_routed_native(p, native, this, args),
        }
    }
}

/// `String(symbol)`: the symbol's description written as `Symbol(description)`. A symbol passed to
/// the `String` constructor is rare, so its text is built off the hot path.
#[cold]
#[inline(never)]
fn symbol_descriptive_text(description: Option<&str>) -> JsString {
    JsString::from(format!("Symbol({})", description.unwrap_or("")))
}

/// `Number ** Number` (`Math.pow`), the value `staged::math::power` computes.
pub fn exponentiate(base: f64, exponent: f64) -> f64 {
    crate::staged::math::power(base, exponent)
}

/// The entry that runs a native's call (`Vm::call_native_dispatch`), one per family of
/// natives that share an implementation; `Table` for the natives no family claims.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub(super) enum NativeFamily {
    /// Not derived yet (`Vm::native_families`).
    Unresolved,
    WasmExport,
    Generator,
    ArrayCallback,
    StringHtml,
    Finalization,
    Disposal,
    Collection,
    WasmJs,
    ShadowRealm,
    ShadowRealmCalled,
    WeakCalled,
    TypedArray,
    TypedArrayCalled,
    Atomics,
    Test262Agent,
    BigInt,
    Promise,
    /// The reaction natives of async-from-sync iteration and async generators' `return`.
    AsyncReaction,
    ObjectStatic,
    LazyDataProperty,
    ProxyRevoke,
    DataView,
    Table,
}

impl Vm {
    /// `native`'s family, by the families' own membership tests in their precedence order: the
    /// string, RegExp and Math methods belong to none of the families after them.
    fn native_family(native: Native) -> NativeFamily {
        Self::native_family_head(native)
            .or_else(|| Self::native_family_middle(native))
            .or_else(|| Self::native_family_tail(native))
            .unwrap_or(NativeFamily::Table)
    }

    fn native_family_head(native: Native) -> Option<NativeFamily> {
        use NativeFamily as F;
        match native {
            Native::WasmExportedFunction => return Some(F::WasmExport),
            Native::GeneratorNext | Native::GeneratorReturn | Native::GeneratorThrow => {
                return Some(F::Generator);
            }
            _ => {}
        }
        if native.is_string_regexp_or_math() {
            return Some(F::Table);
        }
        if native.is_array_callback() {
            return Some(F::ArrayCallback);
        }
        if super::string::is_string_html_method(native) {
            return Some(F::StringHtml);
        }
        if Self::is_finalization_native(native) {
            return Some(F::Finalization);
        }
        if Self::is_disposal_native(native) {
            return Some(F::Disposal);
        }
        if Self::is_collection_native(native) {
            return Some(F::Collection);
        }
        #[cfg(feature = "wasm")]
        if super::wasm_js::is_wasm_js_native(native) {
            return Some(F::WasmJs);
        }
        None
    }

    fn native_family_middle(native: Native) -> Option<NativeFamily> {
        use NativeFamily as F;
        match native {
            Native::ShadowRealmEvaluate
            | Native::ShadowRealmImportValue
            | Native::ShadowRealmImportValueFulfilled
            | Native::ShadowRealmWrappedFunction => return Some(F::ShadowRealm),
            Native::ShadowRealm => return Some(F::ShadowRealmCalled),
            Native::WeakMap | Native::WeakSet | Native::WeakRef => return Some(F::WeakCalled),
            _ => {}
        }
        if native.is_typed_array_method() || native.is_typed_array_iterator() {
            return Some(F::TypedArray);
        }
        if native.is_typed_array_constructor() {
            return Some(F::TypedArrayCalled);
        }
        if native.is_atomics_native() {
            return Some(F::Atomics);
        }
        None
    }

    fn native_family_tail(native: Native) -> Option<NativeFamily> {
        use NativeFamily as F;
        match native {
            Native::Test262Agent => return Some(F::Test262Agent),
            _ if native.is_bigint_native() => return Some(F::BigInt),
            _ if native.is_promise_native() => return Some(F::Promise),
            Native::AsyncFromSyncValue
            | Native::AsyncFromSyncValueRejected
            | Native::AsyncGeneratorReturnFulfilled
            | Native::AsyncGeneratorReturnRejected
            | Native::AsyncGeneratorDelegateReturnStart => return Some(F::AsyncReaction),
            _ if native.is_object_static() => return Some(F::ObjectStatic),
            Native::LazyDataProperty => return Some(F::LazyDataProperty),
            Native::ProxyRevoke => return Some(F::ProxyRevoke),
            _ if native.is_data_view_native() => return Some(F::DataView),
            _ => {}
        }
        None
    }
}

impl Vm {
    /// Write `console`'s arguments to the host's stream, separated by spaces: Node's console
    /// prints all of them rather than only the first. Console output is I/O bound: the host write
    /// and the text it sends cost more than any allocation of the text here.
    #[cold]
    #[inline(never)]
    fn console_write(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
        capability: crate::host::CapabilityId,
    ) -> Result<Value, JsError> {
        let mut text = String::new();
        for (index, argument) in args.iter().enumerate() {
            if index != 0 {
                text.push(' ');
            }
            let value = self.to_string(p, *argument)?;
            text.push_str(&value);
        }
        HostContext::new(&mut *self.host).invoke(capability, Some(&text));
        Ok(Value::UNDEFINED)
    }
}
