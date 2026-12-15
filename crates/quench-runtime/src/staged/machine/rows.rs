//! The op rows of the machine primitives: the one enum of each concept. A row names an
//! operation by its machine meaning, not a language's; rules that have a language meaning (a
//! Wasm operator, a JavaScript operation) map to a row once, in the backend that executes it.

use crate::staged::wasm::Width;
use crate::staged::wasm_float::Float;

/// The width and kind of a machine value or memory cell: an integer or float word, a narrow
/// integer cell, or a 128-bit vector.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lane {
    I8,
    I16,
    I32,
    I64,
    F32,
    F64,
    V128,
}

impl From<Width> for Lane {
    fn from(width: Width) -> Self {
        match width {
            Width::I32 => Self::I32,
            Width::I64 => Self::I64,
        }
    }
}

impl From<Float> for Lane {
    fn from(float: Float) -> Self {
        match float {
            Float::F32 => Self::F32,
            Float::F64 => Self::F64,
        }
    }
}

/// How a load narrower than its result extends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Extend {
    Zero,
    Sign,
}

/// A two-operand row: integer arithmetic, bitwise and division, or float arithmetic.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Binary {
    Add,
    Sub,
    Mul,
    MulHighSigned,
    MulHighUnsigned,
    And,
    Or,
    Xor,
    ShiftLeft,
    ShiftRightUnsigned,
    ShiftRightSigned,
    RotateLeft,
    RotateRight,
    DivideSigned,
    DivideUnsigned,
    RemainderSigned,
    RemainderUnsigned,
    FloatAdd,
    FloatSub,
    FloatMul,
    FloatDiv,
    FloatMax,
    FloatMin,
    FloatCopySign,
}

/// A comparison row: its flag is a word that holds 0 or 1 (an `i8` lane); the integer
/// relations test the operands at their own width.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Relation {
    Equal,
    NotEqual,
    SignedLess,
    SignedLessEqual,
    SignedGreater,
    SignedGreaterEqual,
    UnsignedLess,
    UnsignedLessEqual,
    UnsignedGreater,
    UnsignedGreaterEqual,
    FloatEqual,
    FloatNotEqual,
    FloatLess,
    FloatLessEqual,
    FloatGreater,
    FloatGreaterEqual,
    FloatUnordered,
    FloatUnorderedEqual,
}

/// What a language operator is on the machine: a comparison row, a two-operand row, or the
/// signed remainder, a row behind the guard of its overflowing quotient.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MachineOperator {
    Relation(Relation),
    Binary(Binary),
    SignedRemainder,
}

/// The order a comparison tests, apart from the domain it reads its operands in: a backend
/// builds its condition codes from it (`Relation::order`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Order {
    Equal,
    NotEqual,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
    Unordered,
    UnorderedEqual,
}

impl Relation {
    /// The order the relation tests, and whether it reads its operands as floats.
    pub const fn order(self) -> (Order, bool) {
        match self {
            Self::Equal => (Order::Equal, false),
            Self::NotEqual => (Order::NotEqual, false),
            Self::SignedLess | Self::UnsignedLess => (Order::Less, false),
            Self::SignedLessEqual | Self::UnsignedLessEqual => (Order::LessEqual, false),
            Self::SignedGreater | Self::UnsignedGreater => (Order::Greater, false),
            Self::SignedGreaterEqual | Self::UnsignedGreaterEqual => (Order::GreaterEqual, false),
            Operation::Move { .. } | Operation::LoadConst { .. } |
            Operation::LoadLocalPlain { .. } | Operation::StoreLocalPlain { .. } |
            Operation::LoadLocalChecked { .. } | Operation::StoreLocalChecked { .. } |
            Operation::InitializeLocal { .. } | Operation::Jump { .. } |
            Operation::JumpIf { .. } | Operation::LoadThis { .. } | Operation::LoadCallee { .. } |
            Operation::Number { .. } | Operation::RequireObjectCoercible { .. } |
            Operation::RequireIteratorResult { .. } | Operation::LogicalNot { .. } |
            Operation::TypeofIndex { .. } | Operation::TypeofTest { .. } |
            Operation::TypeofString { .. } | Operation::IndexWrite { .. } |
            Operation::AddSite { .. } | Operation::NamingSite { .. } |
            Operation::InstanceOf { .. } | Operation::DirectArray { .. } |
            Operation::ArrayLength { .. } | Operation::TypedLength { .. } |
            Operation::ArrayAppend { .. } | Operation::Allocate { .. } |
            Operation::SuperConstArrayObject2 { .. } | Operation::DefineElement { .. } |
            Operation::Safepoint { .. } | Operation::GuardIdentity { .. } |
            Operation::GuardRealm { .. } | Operation::GuardDeclared { .. } |
            Operation::GuardPrototype { .. } | Operation::GuardShape { .. } |
            Operation::GuardStores { .. } | Operation::BackEdge { .. } |
            Operation::IndexSetHelper { .. } | Operation::LoadName { .. } |
            Operation::Void { .. } | Operation::Unary { .. } | Operation::PropertyKey { .. } |
            Operation::Equality { .. } | Operation::Binary { .. } |
            Operation::LoadEnvLocal { .. } | Operation::StoreEnvLocal { .. } |
            Operation::ArgumentsLength { .. } | Operation::ArgumentGet { .. } |
            Operation::CloneEnv { .. } | Operation::GlobalTypeof { .. } |
            Operation::SetFunctionName { .. } | Operation::GlobalWrite { .. } |
            Operation::GlobalLexicalLoad { .. } | Operation::GlobalLexicalStore { .. } |
            Operation::Protocol { .. } | Operation::ForInNext { .. } |
            Operation::EnumeratedGet { .. } | Operation::FieldStoreMiss { .. } |
            Operation::IteratorCleanupPush { .. } | Operation::IteratorCleanupPop { .. } |
            Operation::StringCaseIndex { .. } | Operation::Suspend { .. } |
            Operation::Nop { .. } | Operation::GetField { .. } | Operation::SetField { .. } |
            Operation::StoreField { .. } | Operation::FieldGetHost { .. } |
            Operation::FieldAdd { .. } | Operation::Delete { .. } |
            Operation::IndexGetHost { .. } | Operation::Call { .. } |
            Operation::SpreadCall { .. } | Operation::SuperCall { .. } |
            Operation::Return { .. } | Operation::Throw { .. } | Operation::ElementRead { .. } |
            Operation::ElementReadOperand { .. } | Operation::IncDecLocal { .. } |
            Operation::ElementWrite { .. } | Operation::LoadCapture { .. } |
            Operation::StoreCapture { .. } | Operation::CompareJump { .. } |
            Operation::WasmFloat { .. } | Operation::WasmInt { .. } | Operation::WasmJump { .. } |
            Operation::BranchTable { .. } | Operation::WasmState { .. } |
            Operation::WasmAccess { .. } | Operation::WasmVector { .. } |
            Operation::Prologue { .. } | Operation::BodyEntry { .. } => self.float_order(),
        }
    }

    /// The order a float relation tests, and that it reads its operands as floats.
    const fn float_order(self) -> (Order, bool) {
        match self {
            Self::FloatEqual => (Order::Equal, true),
            Self::FloatNotEqual => (Order::NotEqual, true),
            Self::FloatLess => (Order::Less, true),
            Self::FloatLessEqual => (Order::LessEqual, true),
            Self::FloatGreater => (Order::Greater, true),
            Self::FloatGreaterEqual => (Order::GreaterEqual, true),
            Self::FloatUnordered => (Order::Unordered, true),
            Self::FloatUnorderedEqual => (Order::UnorderedEqual, true),
            Operation::Move { .. } | Operation::LoadConst { .. } |
            Operation::LoadLocalPlain { .. } | Operation::StoreLocalPlain { .. } |
            Operation::LoadLocalChecked { .. } | Operation::StoreLocalChecked { .. } |
            Operation::InitializeLocal { .. } | Operation::Jump { .. } |
            Operation::JumpIf { .. } | Operation::LoadThis { .. } | Operation::LoadCallee { .. } |
            Operation::Number { .. } | Operation::RequireObjectCoercible { .. } |
            Operation::RequireIteratorResult { .. } | Operation::LogicalNot { .. } |
            Operation::TypeofIndex { .. } | Operation::TypeofTest { .. } |
            Operation::TypeofString { .. } | Operation::IndexWrite { .. } |
            Operation::AddSite { .. } | Operation::NamingSite { .. } |
            Operation::InstanceOf { .. } | Operation::DirectArray { .. } |
            Operation::ArrayLength { .. } | Operation::TypedLength { .. } |
            Operation::ArrayAppend { .. } | Operation::Allocate { .. } |
            Operation::SuperConstArrayObject2 { .. } | Operation::DefineElement { .. } |
            Operation::Safepoint { .. } | Operation::GuardIdentity { .. } |
            Operation::GuardRealm { .. } | Operation::GuardDeclared { .. } |
            Operation::GuardPrototype { .. } | Operation::GuardShape { .. } |
            Operation::GuardStores { .. } | Operation::BackEdge { .. } |
            Operation::IndexSetHelper { .. } | Operation::LoadName { .. } |
            Operation::Void { .. } | Operation::Unary { .. } | Operation::PropertyKey { .. } |
            Operation::Equality { .. } | Operation::Binary { .. } |
            Operation::LoadEnvLocal { .. } | Operation::StoreEnvLocal { .. } |
            Operation::ArgumentsLength { .. } | Operation::ArgumentGet { .. } |
            Operation::CloneEnv { .. } | Operation::GlobalTypeof { .. } |
            Operation::SetFunctionName { .. } | Operation::GlobalWrite { .. } |
            Operation::GlobalLexicalLoad { .. } | Operation::GlobalLexicalStore { .. } |
            Operation::Protocol { .. } | Operation::ForInNext { .. } |
            Operation::EnumeratedGet { .. } | Operation::FieldStoreMiss { .. } |
            Operation::IteratorCleanupPush { .. } | Operation::IteratorCleanupPop { .. } |
            Operation::StringCaseIndex { .. } | Operation::Suspend { .. } |
            Operation::Nop { .. } | Operation::GetField { .. } | Operation::SetField { .. } |
            Operation::StoreField { .. } | Operation::FieldGetHost { .. } |
            Operation::FieldAdd { .. } | Operation::Delete { .. } |
            Operation::IndexGetHost { .. } | Operation::Call { .. } |
            Operation::SpreadCall { .. } | Operation::SuperCall { .. } |
            Operation::Return { .. } | Operation::Throw { .. } | Operation::ElementRead { .. } |
            Operation::ElementReadOperand { .. } | Operation::IncDecLocal { .. } |
            Operation::ElementWrite { .. } | Operation::LoadCapture { .. } |
            Operation::StoreCapture { .. } | Operation::CompareJump { .. } |
            Operation::WasmFloat { .. } | Operation::WasmInt { .. } | Operation::WasmJump { .. } |
            Operation::BranchTable { .. } | Operation::WasmState { .. } |
            Operation::WasmAccess { .. } | Operation::WasmVector { .. } |
            Operation::Prologue { .. } | Operation::BodyEntry { .. } => unreachable!(),
        }
    }

    /// Whether the integer relation reads its operands as signed.
    pub const fn is_signed(self) -> bool {
        matches!(
            self,
            Self::SignedLess
                | Self::SignedLessEqual
                | Self::SignedGreater
                | Self::SignedGreaterEqual
        )
    }
}

/// A one-operand row: a conversion to the lane it names, a bit count, or a float rounding.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unary {
    ZeroExtend(Lane),
    SignExtend(Lane),
    Narrow(Lane),
    Promote,
    Demote,
    Bitcast(Lane),
    FromSigned(Lane),
    FromUnsigned(Lane),
    ToSignedSaturating(Lane),
    ToUnsignedSaturating(Lane),
    LeadingZeros,
    TrailingZeros,
    PopulationCount,
    FloatNegate,
    FloatAbsolute,
    Ceiling,
    Floor,
    Truncate,
    Nearest,
    SquareRoot,
}
