//! The lane frame as the staged `WasmFrame` over `Concrete`: Wasm scalars, vectors, globals and memory.

use quench_runtime::staged::Arenas;
use super::*;

impl<const ACC: u8, const MODE: u8> WasmFrame<Concrete> for LaneFrame<ACC, MODE> {
    /// A Wasm scalar read straight from the register file (never the carried accumulator, which
    /// stands for one operand only). An i32 or f32 is its encoded integer; a 64-bit payload is held
    /// in place where untagged; a raw f64 is its word.
    #[inline(always)]
    fn wasm_read(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        register: Register,
        rep: WasmRep,
    ) -> Option<u64> {
        self.frame_wasm_read(_stage, register, rep)
    }

    /// Define `register` with a Wasm scalar `word` in `rep`'s representation: an i32 or f32 as an
    /// encoded integer, a boxed 64-bit payload only where it is untagged (else the row leaves), a
    /// raw f64 or a tagged word as it is.
    #[inline(always)]
    fn wasm_write(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        register: Register,
        word: u64,
        rep: WasmRep,
    ) -> Option<u64> {
        self.frame_wasm_write(_stage, register, word, rep)
    }

    /// A raw register's word, read as it is: a raw i64 or f64 record's operand (`raw_representation`)
    /// is its machine word, so no tag is checked and nothing is unboxed.
    #[inline(always)]
    fn raw_read(&mut self, _stage: &mut Concrete<Arenas>, register: Register) -> Option<u64> {
        Some(self.registers.get(register).to_bits())
    }

    /// Define `register` with the raw machine word `word`, as the raw record's result: stored as the
    /// register's bits, with no boxing (a word a tag claims is stored as it is).
    #[inline(always)]
    fn raw_write(&mut self, _stage: &mut Concrete<Arenas>, register: Register, word: u64) -> Option<u64> {
        self.registers.set(register, Value::from_bits(word));
        Some(word)
    }

    /// The VM's load of the global bound in `binding`, where the frame holds the rules (`globals`).
    #[inline(always)]
    fn wasm_global_load(&mut self, _stage: &mut Concrete<Arenas>, binding: u64) -> Option<u64> {
        self.frame_wasm_global_load(_stage, binding)
    }

    /// The VM's store of `value` to the mutable global bound in `binding`, where the frame holds the
    /// rules (`globals`); a binding that is no such global leaves the row to its miss.
    #[inline(always)]
    fn wasm_global_store(&mut self, _stage: &mut Concrete<Arenas>, binding: u64, value: u64) -> Option<()> {
        self.frame_wasm_global_store(_stage, binding, value)
    }

    /// The running instance's slot `slot`, as its register encoding, where the lane holds the
    /// instance-state rules (`globals`).
    #[inline(always)]
    fn wasm_instance_slot(&mut self, _stage: &mut Concrete<Arenas>, slot: u32) -> Option<u64> {
        self.frame_wasm_instance_slot(_stage, slot)
    }

    /// The 16 bytes of the vector `register` holds, where the lane holds the vector rules (`vectors`).
    #[inline(always)]
    fn vector(&mut self, _stage: &mut Concrete<Arenas>, register: Register) -> Option<[u8; 16]> {
        let vectors = self.vectors?;
        // SAFETY: the context is the running lane's, which `row_frame` took it from.
        unsafe {
            crate::dispatch_fast::wasm_instance::wasm_vector_read(
                vectors.context,
                self.registers.get(register),
            )
        }
    }

    /// The 16 bytes of the vector constant `constant` names: the constant's word, read as a vector.
    #[inline(always)]
    fn vector_constant(&mut self, stage: &mut Concrete<Arenas>, constant: Constant) -> Option<[u8; 16]> {
        self.frame_vector_constant(stage, constant)
    }

    /// Define `register` with the vector `bytes` in a fresh cell, answering its word.
    #[inline(always)]
    fn set_vector(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        register: Register,
        bytes: [u8; 16],
    ) -> Option<u64> {
        self.frame_set_vector(_stage, register, bytes)
    }

    /// The bytes of the function's memory, where the row addresses them directly (`memory`).
    #[inline(always)]
    fn direct_memory(&mut self) -> Option<&mut [u8]> {
        self.frame_direct_memory()
    }

    /// The bytes of the Wasm memory value in `register`, resolved through the lane context
    /// (`wasm_memory_of`), and its index type. A memory the lane cannot address leaves the row.
    #[inline(always)]
    fn wasm_memory(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        register: Register,
    ) -> Option<(&mut [u8], bool)> {
        self.frame_wasm_memory(_stage, register)
    }

    /// The page size of the Wasm memory value in `register`, through the lane context.
    #[inline(always)]
    fn wasm_memory_page_bits(&mut self, _stage: &mut Concrete<Arenas>, register: Register) -> Option<u32> {
        self.frame_wasm_memory_page_bits(_stage, register)
    }
}
