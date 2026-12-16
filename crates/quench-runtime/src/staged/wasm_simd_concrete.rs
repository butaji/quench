//! The SIMD stage on bits: vectors are `u128`, the native rows and the operators' kernels are the
//! shared bodies of `wasm_simd_rules`, and the shuffle is the interpreter's own. The interpreter runs
//! every vector operator through it (`wasm_simd::operation::step`); the tests run every row against its
//! kernel, which is the oracle the Wasm tier's vector instructions must equal.

use super::wasm_simd_rules::{Native, WasmSimd, kernel_bits, native_bits, shuffle_bits};
use crate::wasm::V128_BYTES;

pub(crate) struct ConcreteSimd;

impl WasmSimd for ConcreteSimd {
    type Value = u128;
    type Scalar = u64;

    fn constant_vector(&mut self, bits: u128) -> u128 {
        bits
    }

    fn vector_native(&mut self, native: Native, left: u128, right: Option<u128>) -> u128 {
        native_bits(native, left, right.unwrap_or(0))
    }

    /// The kernel's bits, the scalar in their low word.
    fn scalar_kernel(&mut self, selector: u32, left: u128, right: Option<u128>) -> u64 {
        self.vector_kernel(selector, left, right) as u64
    }

    fn vector_kernel(&mut self, selector: u32, left: u128, right: Option<u128>) -> u128 {
        kernel_bits(selector, left, right)
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn vector_shuffle(&mut self, lanes: [u8; V128_BYTES], left: u128, right: u128) -> u128 {
        shuffle_bits(left, right, lanes)
    }
}
