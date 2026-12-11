//! The Wasm part of a register frame: its scalar, raw and vector registers and the linear
//! memories and instance state a Wasm row reaches.

use super::values::VECTOR_BYTES;
use super::{Constant, Frame, Stage, WasmRep};
use crate::bytecode::Register;

/// A frame's reading of the Wasm rows' registers, memories and instance state; a frame with no
/// such registers declines each, leaving the row to its miss.
pub trait WasmFrame<S: Stage>: Frame<S> {
    /// `register`'s Wasm scalar word in the representation `rep` names (zero-extended integer or
    /// IEEE bits); `None` where the frame does not hold it so, which leaves the row to its miss.
    #[inline(always)]
    fn wasm_read(&mut self, _stage: &mut S, _register: Register, _rep: WasmRep) -> Option<S::Word> {
        None
    }

    /// Define `register` with the Wasm scalar `word` in the representation `rep` names, returning
    /// its tagged word; `None` where the frame cannot make that value in place.
    #[inline(always)]
    fn wasm_write(
        &mut self,
        _stage: &mut S,
        _register: Register,
        _word: S::Word,
        _rep: WasmRep,
    ) -> Option<S::Word> {
        None
    }

    /// `register`'s machine word as it is, with no tag check: a raw register (`WasmRep::RawBits64`,
    /// `staged::raw_representation`) holds its i64 or f64 bits. `None` where the frame does not hold
    /// registers so.
    #[inline(always)]
    fn raw_read(&mut self, _stage: &mut S, _register: Register) -> Option<S::Word> {
        None
    }

    /// Define `register` with the raw machine word `word`, unboxed and untagged, returning the word;
    /// `None` where the frame cannot define it so.
    #[inline(always)]
    fn raw_write(
        &mut self,
        _stage: &mut S,
        _register: Register,
        _word: S::Word,
    ) -> Option<S::Word> {
        None
    }

    /// The Wasm global bound in `binding` (the register encoding of its binding), as the register
    /// encoding its slot holds; `None` where the frame cannot load it, which leaves the row to its miss.
    #[inline(always)]
    fn wasm_global_load(&mut self, _stage: &mut S, _binding: S::Word) -> Option<S::Word> {
        None
    }

    /// Store `value` (a register encoding) to the mutable Wasm global bound in `binding`; `None`
    /// where the frame cannot, which leaves the row to its miss.
    #[inline(always)]
    fn wasm_global_store(
        &mut self,
        _stage: &mut S,
        _binding: S::Word,
        _value: S::Word,
    ) -> Option<()> {
        None
    }

    /// The running instance's slot `slot` as its register encoding (`WasmInstanceBinding`); `None`
    /// where the frame cannot read it, which leaves the row to its miss.
    #[inline(always)]
    fn wasm_instance_slot(&mut self, _stage: &mut S, _slot: u32) -> Option<S::Word> {
        None
    }

    /// The 16 bytes of the vector `register` holds; `None` where it holds no vector.
    #[inline(always)]
    fn vector(&mut self, _stage: &mut S, _register: Register) -> Option<[u8; VECTOR_BYTES]> {
        None
    }

    /// The 16 bytes of the vector constant `constant` names; `None` where it names none.
    #[inline(always)]
    fn vector_constant(
        &mut self,
        _stage: &mut S,
        _constant: Constant,
    ) -> Option<[u8; VECTOR_BYTES]> {
        None
    }

    /// Define `register` with the vector `bytes` in a fresh cell, returning its tagged word; `None`
    /// where the frame cannot make it, which leaves the row to its miss.
    #[inline(always)]
    fn set_vector(
        &mut self,
        _stage: &mut S,
        _register: Register,
        _bytes: [u8; VECTOR_BYTES],
    ) -> Option<S::Word> {
        None
    }

    /// The bytes of the linear memory a direct access addresses (the function's memory, which the
    /// frame resolved); `None` where the frame holds none, which leaves the row to its miss.
    #[inline(always)]
    fn direct_memory(&mut self) -> Option<&mut [u8]> {
        None
    }

    /// The bytes of the linear memory the Wasm memory value in `register` names, and whether its
    /// index is an i64 (memory64); `None` where the frame does not resolve it, which leaves the row
    /// to its miss.
    #[inline(always)]
    fn wasm_memory(&mut self, _stage: &mut S, _register: Register) -> Option<(&mut [u8], bool)> {
        None
    }

    /// The log2 of the page size of the Wasm memory value in `register` (16 for the 64 KiB page),
    /// which `memory.size` counts in; `None` where the frame does not resolve it, which leaves the
    /// row to its miss.
    #[inline(always)]
    fn wasm_memory_page_bits(&mut self, _stage: &mut S, _register: Register) -> Option<u32> {
        None
    }
}
