//! Pure value operations. Each is total on its slot: the facts that made the operands
//! that slot are the only precondition, so no operation carries a check.

/// One-operand operations.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Unary {
    Negate,
    Not,
    Abs,
    Sqrt,
    Floor,
    Ceil,
    Truncate,
    CountLeadingZeros,
    CountTrailingZeros,
    PopCount,
}

/// Two-operand operations. Integer forms wrap (two's complement); overflow that the
/// language would observe is excluded by a range fact before the Block reaches here.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Binary {
    Add,
    Subtract,
    Multiply,
    /// Integer: truncating, divisor proven non-zero. Float: IEEE.
    Divide,
    /// Floor division (Lua `//`): integer divisor proven non-zero.
    FloorDivide,
    /// Integer: truncating remainder. Float: fmod.
    Remainder,
    /// Remainder with the divisor's sign (Lua `%`).
    Modulo,
    And,
    Or,
    Xor,
    ShiftLeft,
    ShiftRightSigned,
    ShiftRightUnsigned,
    RotateLeft,
    RotateRight,
    Minimum,
    Maximum,
    CopySign,
}

/// Comparisons; each yields a [`crate::Slot::Bit`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Compare {
    Equal,
    NotEqual,
    Less,
    LessOrEqual,
    Greater,
    GreaterOrEqual,
    /// Unsigned integer orders (Wasm `lt_u` ...).
    LessUnsigned,
    LessOrEqualUnsigned,
    GreaterUnsigned,
    GreaterOrEqualUnsigned,
}
