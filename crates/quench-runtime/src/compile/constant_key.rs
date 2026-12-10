//! Borrowed constant key representation used for constant-pool deduplication.

use crate::bytecode::Constant;

/// A constant's identity for deduplication, borrowed from it: numbers by their bits, so
/// `-0` and each NaN payload stay distinct.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum ConstantKey<'a> {
    Number(u64),
    WasmBits64(u64),
    WasmV128(&'a [u8; crate::wasm::V128_BYTES]),
    ExactInt64(i64),
    Float64(u64),
    String(&'a str),
    StringUnits(&'a [u16]),
    BigInt(&'a num_bigint::BigInt),
    Boolean(bool),
    Null,
    Undefined,
}

impl<'a> ConstantKey<'a> {
    fn from_scalar(value: &'a Constant) -> Option<Self> {
        Some(match value {
            Constant::Number(value) => Self::Number(value.to_bits()),
            Constant::ExactInt64(value) => Self::ExactInt64(*value),
            Constant::Float64(value) => Self::Float64(value.to_bits()),
            Constant::Boolean(value) => Self::Boolean(*value),
            Constant::Null => Self::Null,
            Constant::Undefined => Self::Undefined,
            _ => return None,
        })
    }
}

impl<'a> From<&'a Constant> for ConstantKey<'a> {
    fn from(value: &'a Constant) -> Self {
        if let Some(scalar) = Self::from_scalar(value) {
            return scalar;
        }
        match value {
            Constant::WasmBits64(bits) => Self::WasmBits64(*bits),
            Constant::WasmV128(bits) => Self::WasmV128(bits),
            Constant::String(value) => Self::String(value),
            Constant::StringUnits(value) => Self::StringUnits(value),
            Constant::BigInt(value) => Self::BigInt(value),
            _ => unreachable!("scalar constants handled above"),
        }
    }
}
