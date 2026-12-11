//! Constant pool serialization helpers for binary program encoding.

use super::*;

/// The program's constants, each as its tag and its value.
pub(super) fn write_constants(out: &mut BinaryWriter, program: &crate::bytecode::ResidualProgram) {
    out.u32(program.constants.len() as u32);
    for value in &program.constants {
        write_constant(out, value);
    }
}

fn write_constant(out: &mut BinaryWriter, value: &Constant) {
    if write_scalar_constant(out, value) {
        return;
    }
    match value {
        Constant::WasmV128(bits) => {
            out.u8(WASM_V128_TAG);
            out.bytes.extend_from_slice(bits);
        }
        Constant::WasmBits64(bits) => {
            out.u8(WASM_BITS64_TAG);
            out.u64(*bits);
        }
        Constant::String(value) => {
            out.u8(CONSTANT_STRING);
            out.string(value);
        }
        Constant::StringUnits(value) => {
            out.u8(CONSTANT_STRING_UNITS);
            out.u16s(value);
        }
        Constant::BigInt(value) => {
            out.u8(CONSTANT_BIG_INT);
            out.string(&value.to_string());
        }
        _ => unreachable!("scalar constants handled above"),
    }
}

fn write_scalar_constant(out: &mut BinaryWriter, value: &Constant) -> bool {
    match value {
        Constant::Number(value) => {
            out.u8(CONSTANT_NUMBER);
            out.u64(value.to_bits());
        }
        Constant::ExactInt64(value) => {
            out.u8(CONSTANT_EXACT_INT64);
            out.u64(*value as u64);
        }
        Constant::Float64(value) => {
            out.u8(CONSTANT_FLOAT64);
            out.u64(value.to_bits());
        }
        Constant::Boolean(value) => {
            out.u8(if *value { CONSTANT_TRUE } else { CONSTANT_FALSE });
        }
        Constant::Null => out.u8(CONSTANT_NULL),
        Constant::Undefined => out.u8(CONSTANT_UNDEFINED),
        _ => return false,
    }
    true
}
