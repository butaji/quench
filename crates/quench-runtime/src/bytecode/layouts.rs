//! Constants, effects, and the layouts that name operand and result shapes.

use super::*;

pub(crate) const NO_OPTIONAL_REGISTER: Register = 0;
pub const OPTIONAL_REGISTER_BIAS: Register = 1;

#[quench_macros::test_visible]
/// The field encoding of an optional register operand.
pub(crate) const fn encode_optional_register(register: Option<Register>) -> Register {
    match register {
        Some(register) => register + OPTIONAL_REGISTER_BIAS,
        None => NO_OPTIONAL_REGISTER,
    }
}
/// Field B of a `Return` of no values (a Lua `return` of none, or a body's end): its activation's
/// value is the `undefined` its register holds, and its value count zero
/// (`Vm::settle_return_count`). No tier folds such a `Return` into another record
/// (`WideInstruction::returns_no_values`).
pub const RETURN_NO_VALUES: Register = 1;
/// Field B of a `Return` of its register's one value.
pub const RETURN_ONE_VALUE: Register = 0;
pub(crate) const SINGLE_ARGUMENT_CALL_ARGUMENT_COUNT: u16 = 1;
pub(crate) const NUMERIC_LOCAL_DECREMENT_FLAG: Register = RETURN_REGISTER;
pub(crate) const NUMERIC_LOCAL_INC_STORE: u16 = 1;
pub(crate) const NO_NUMERIC_LOCAL_STORE_MARKER: u16 = 0;
pub const NUMERIC_LOCAL_TARGET: u16 = SET_THIS_REGISTER;
pub(crate) const FUNCTION_NAME_PREFIX_NONE: u32 = 0;
pub(crate) const FUNCTION_NAME_PREFIX_GETTER: u32 = 1;
pub(crate) const FUNCTION_NAME_PREFIX_SETTER: u32 = 2;
pub(crate) const ARRAY_INDEX_SENTINEL: u32 = u32::MAX;
pub(super) const NO_RESULT_FLAGS: Register = 0;
#[derive(Clone, Debug)]
pub enum Constant {
    Number(f64),
    /// Shared with the heap strings materialized from it (`JsString::from_shared_text`), so a
    /// long literal's text is held once.
    String(std::rc::Rc<str>),
    /// Boxed so that the rare wide payloads do not size every constant of the program table
    /// (a `BigInt` is 32 bytes inline; boxed, the enum is 24 bytes).
    StringUnits(Box<[u16]>),
    BigInt(Box<num_bigint::BigInt>),
    WasmBits64(u64),
    WasmV128([u8; crate::wasm::V128_BYTES]),
    ExactInt64(i64),
    Float64(f64),
    Boolean(bool),
    Null,
    Undefined,
}
const _: () = assert!(size_of::<Constant>() == 24);
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Effect(pub(super) u8);

impl Effect {
    pub(super) const PURE: Self = Self(0);
    pub(super) const READS_HEAP: Self = Self(1 << 0);
    pub(super) const WRITES_HEAP: Self = Self(1 << 1);
    pub(super) const THROWS: Self = Self(1 << 2);
    pub(super) const CONTROL: Self = Self(1 << 3);

    #[inline]
    pub(crate) const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    #[inline]
    pub(crate) const fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImmediateLayout {
    Scalar,
    CaptureDepthAndSlot,
    CallWindow,
    CallWindowWithEvalFlags,
    SingleArgumentCallWindowWithEvalFlags,
    ConstructCountAndFlags,
    RegisterPair,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResultLayout {
    Register,
    RegisterReadWrite,
    Returnable,
    ReturnableAndThis,
    NumericReturnable,
}

/// The value an activation's registers start with. Wasm functions start at
/// i32 zero, the default of i32 and f32 locals, so those locals need no
/// prologue fill; both values are non-references, which collection skips.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum InitialRegister {
    #[default]
    Undefined,
    I32Zero,
}

impl InitialRegister {
    #[inline]
    pub fn value(self) -> crate::Value {
        match self {
            Self::Undefined => crate::Value::UNDEFINED,
            Self::I32Zero => crate::Value::integer(0),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ControlFlowLayout {
    Fallthrough,
    Call,
    Jump,
    ConditionalJump,
    /// Continues at one of the `Jump` entries that follow the instruction;
    /// the immediate counts the cases before the final default entry.
    BranchTable,
    Terminal,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldLayout {
    ResultRegister,
    Unused,
    Register,
    WriteRegister,
    ReadWriteRegister,
    /// A register the instruction may also write its result to (`NO_OPTIONAL_REGISTER` for
    /// none): an output.
    OptionalRegister,
    /// A register the instruction reads when present (`NO_OPTIONAL_REGISTER` for none): an
    /// input, encoded as `OptionalRegister` is.
    OptionalReadRegister,
    NumericLocalTarget,
    NumericLocalStoreMarker,
    FunctionIndex,
    ConstructArguments,
    ElementCount,
    RegisterWindowBase,
    RegisterCount,
    FieldBase,
    CacheSiteIndex,
    FieldLookupCacheSiteIndex,
    WideIndexChunk,
    BooleanFlag,
    Operand,
    NumericIndexOperand,
    BinaryOperator,
    /// A 16-bit two's-complement operand carried in the instruction.
    SignedConstant,
    /// The payload type a Wasm exception field read carries (`staged::wasm_exception::PayloadType`).
    WasmPayloadType,
    /// A struct read's field's static payload offset, a 16-bit byte offset carried in the operand
    /// (`wasm::gc::static_offset`); not a register.
    StaticOffset,
}

/// How dynamic property/index keys behave on lookup and assignment.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum KeyRule {
    /// ECMAScript coercion: array-index strings match array indices, objects invoke `ToPropertyKey`.
    #[default]
    CoerceToString = 0,
    /// Typed value keys: exact integers/integral floats index numeric slots without string coercion;
    /// string keys stay string properties and other non-nullish keys live in value-keyed storage.
    TypedValue = 1,
}

binary_tags!(KeyRule { CoerceToString = 0, TypedValue = 1 });

/// The type of a dynamic key, as far as a key rule reads it (`KeyRule::classify`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyType {
    /// `undefined` (Lua's `nil`) or a deleted hole: no key at all.
    Absent,
    /// A string.
    String,
    /// Any other value: a number, a boolean, an object.
    Value,
}

/// Where an indexed access's key goes under a key rule (`KeyRule::classify`): the one home of that decision, which
/// the interpreter runs per access on the key it holds and a projection runs once on the key's type it proves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyClass {
    /// No entry: a read finds nothing, a store is refused.
    Absent,
    /// The named property of the key's text (its atom): a string under typed-value keys.
    Named,
    /// A numeric slot or another value-keyed entry: any other key under typed-value keys.
    Valued,
    /// ECMAScript's `ToPropertyKey` decides it, an array index or a name alike (`KeyRule::CoerceToString`).
    Coerced,
}

impl KeyRule {
    /// Where a key of type `key` goes under this rule.
    pub const fn classify(self, key: KeyType) -> KeyClass {
        match (self, key) {
            (Self::CoerceToString, _) => KeyClass::Coerced,
            (Self::TypedValue, KeyType::Absent) => KeyClass::Absent,
            (Self::TypedValue, KeyType::String) => KeyClass::Named,
            (Self::TypedValue, KeyType::Value) => KeyClass::Valued,
        }
    }
}
