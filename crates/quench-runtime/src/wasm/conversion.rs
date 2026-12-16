//! Scalar conversions keep selector, input/output type, and semantics together.

use crate::staged::wasm_scalar_lists::scalar_conversion_list;

#[cfg(not(stencil_build))]
#[cfg(test)]
use super::WasmTrap;
use super::WasmType;
#[cfg(not(stencil_build))]
#[cfg(test)]
use super::WasmValue;
use super::numeric::selectors;
#[cfg(not(stencil_build))]
#[cfg(test)]
use crate::staged::ConcreteWasm;
use crate::staged::wasm::Width;
#[cfg(not(stencil_build))]
#[cfg(test)]
use crate::staged::wasm_float::convert;
use crate::staged::wasm_float::{Float, Truncation};

macro_rules! scalar_conversions {
    ($value:ident; $($name:ident, $wasm:ident, $source:ident => $result:ident, $body:expr;)+) => {
        selectors!(@decoded ScalarConversionOperator; $($name, $wasm;)+);

        impl ScalarConversionOperator {
            pub fn source_type(self) -> WasmType {
                match self { $(Self::$name => WasmType::$source,)+ }
            }

            pub fn result_type(self) -> WasmType {
                match self { $(Self::$name => WasmType::$result,)+ }
            }

            /// The conversion written out on its own: the oracle `ConcreteWasm::convert` is tested
            /// against; execution goes through `evaluate`.
            #[cfg(test)]
            pub(crate) fn apply(self, value: WasmValue) -> Result<WasmValue, WasmTrap> {
                match (self, value) {
                    $((Self::$name, WasmValue::$source($value)) => Ok($body),)+
                    _ => unreachable!("validated Wasm scalar conversion operand"),
                }
            }
        }
    };
}

impl ScalarConversionOperator {
    /// The integers a trapping float-to-integer conversion may produce; `None` for every other
    /// conversion, which cannot trap.
    // Out of line in MIR in the stencil crate, where every function is MIR-inlinable
    // (`-Z cross-crate-inline-threshold=always` in quench-bjit's stencil-rustc-flags.txt): inlined there,
    // it moved six Wasm conversion rows' code off what LLVM makes of the call (4 longer by 6 bytes).
    #[cfg_attr(stencil_build, rustc_no_mir_inline)]
    pub(crate) fn truncation(self) -> Option<Truncation> {
        self.float_to_integer()
            .filter(|&(_, saturating)| !saturating)
            .map(|(truncation, _)| truncation)
    }

    /// The integers a float-to-integer conversion produces, and whether it saturates instead of
    /// trapping outside them; `None` for every other conversion.
    #[inline]
    pub(crate) fn float_to_integer(self) -> Option<(Truncation, bool)> {
        let (signed, saturating) = match self {
            Self::TruncateF32SignedI32
            | Self::TruncateF64SignedI32
            | Self::TruncateF32SignedI64
            | Self::TruncateF64SignedI64 => (true, false),
            Self::TruncateF32UnsignedI32
            | Self::TruncateF64UnsignedI32
            | Self::TruncateF32UnsignedI64
            | Self::TruncateF64UnsignedI64 => (false, false),
            Self::SaturateF32SignedI32
            | Self::SaturateF64SignedI32
            | Self::SaturateF32SignedI64
            | Self::SaturateF64SignedI64 => (true, true),
            Self::SaturateF32UnsignedI32
            | Self::SaturateF64UnsignedI32
            | Self::SaturateF32UnsignedI64
            | Self::SaturateF64UnsignedI64 => (false, true),
            _ => return None,
        };
        let truncation = Truncation {
            float: Float::of(self.source_type())?,
            width: Width::of(self.result_type())?,
            signed,
        };
        Some((truncation, saturating))
    }

    /// `apply` through the staged rules (`staged::wasm_float`).
    #[cfg(not(stencil_build))]
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    #[cfg(test)]
    pub(crate) fn evaluate(self, value: WasmValue) -> Result<WasmValue, WasmTrap> {
        let word = convert(&mut ConcreteWasm, self, value.word())?;
        Ok(WasmValue::from_bits(self.result_type(), word))
    }
}

/// The smallest and largest integers of a `bits`-wide signed or unsigned result.
#[cfg(test)]
fn integer_range(bits: u32, signed: bool) -> (i128, i128) {
    if signed {
        (-(1_i128 << (bits - 1)), (1_i128 << (bits - 1)) - 1)
    } else {
        (0, (1_i128 << bits) - 1)
    }
}

/// The declared float-to-integer conversion, trapping or saturating, written from the spec alone:
/// the oracle the staged rules (`staged::wasm_float::convert`, `saturated`) are tested against.
#[cfg(test)]
fn trunc_to_integer(
    value: f64,
    bits: u32,
    signed: bool,
    saturating: bool,
) -> Result<i64, WasmTrap> {
    let (min, max) = integer_range(bits, signed);
    if value.is_nan() {
        return if saturating {
            Ok(0)
        } else {
            Err(WasmTrap::InvalidConversionToInteger)
        };
    }
    let value = value.trunc();
    if value < min as f64 {
        return if saturating {
            Ok(min as i64)
        } else {
            Err(WasmTrap::IntegerOverflow)
        };
    }
    if value >= (max + 1) as f64 {
        return if saturating {
            Ok(max as i64)
        } else {
            Err(WasmTrap::IntegerOverflow)
        };
    }
    Ok(if signed {
        value as i64
    } else {
        value as u64 as i64
    })
}

scalar_conversion_list!(scalar_conversions);
