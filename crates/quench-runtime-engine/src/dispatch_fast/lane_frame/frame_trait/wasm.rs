//! The lane frame as the staged `WasmFrame` over `Concrete`: Wasm scalars, vectors, globals and memory.

use quench_runtime::staged::Arenas;
use super::*;

impl<const ACC: u8> WasmFrame<Concrete<Arenas>> for LaneFrame<ACC> {
    /// A Wasm scalar read straight from the register file (never the carried accumulator, which
    /// stands for one operand only). An i32 or f32 is its encoded integer; a 64-bit payload is held
    /// in place where untagged; a raw f64 is its word.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn wasm_read(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        register: Register,
        rep: WasmRep,
    ) -> Option<u64> {
        crate::dispatch_fast::vector_region::wasm_read_in(&self.registers, register, rep)
    }

    /// Define `register` with a Wasm scalar `word` in `rep`'s representation: an i32 or f32 as an
    /// encoded integer, a boxed 64-bit payload only where it is untagged (else the row leaves), a
    /// raw f64 or a tagged word as it is.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn wasm_write(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        register: Register,
        word: u64,
        rep: WasmRep,
    ) -> Option<u64> {
        crate::dispatch_fast::vector_region::wasm_write_in(&mut self.registers, &self.view.integers, register, word, rep)
    }

    /// A raw register's word, read as it is: a raw i64 or f64 record's operand (`raw_representation`)
    /// is its machine word, so no tag is checked and nothing is unboxed.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn raw_read(&mut self, _stage: &mut Concrete<Arenas>, register: Register) -> Option<u64> {
        Some(self.registers.get(register).to_bits())
    }

    /// Define `register` with the raw machine word `word`, as the raw record's result: stored as the
    /// register's bits, with no boxing (a word a tag claims is stored as it is).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn raw_write(&mut self, _stage: &mut Concrete<Arenas>, register: Register, word: u64) -> Option<u64> {
        self.registers.set(register, Value::from_bits(word));
        Some(word)
    }

    /// The VM's load of the global bound in `binding`, where the frame holds the rules (`globals`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn wasm_global_load(&mut self, _stage: &mut Concrete<Arenas>, binding: u64) -> Option<u64> {
        let globals = self.globals?;
        // SAFETY: the context is the running lane's, which `row_frame` took it from.
        let value = unsafe {
            crate::dispatch_fast::wasm_instance::wasm_global_load(
                globals.context,
                Value::from_bits(binding),
            )?
        };
        Some(value.to_bits())
    }

    /// The VM's store of `value` to the mutable global bound in `binding`, where the frame holds the
    /// rules (`globals`); a binding that is no such global leaves the row to its miss.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn wasm_global_store(&mut self, _stage: &mut Concrete<Arenas>, binding: u64, value: u64) -> Option<()> {
        let globals = self.globals?;
        // SAFETY: as for `wasm_global_load`.
        let stored = unsafe {
            crate::dispatch_fast::wasm_instance::wasm_global_store(
                globals.context,
                Value::from_bits(binding),
                Value::from_bits(value),
            )
        };
        stored.then_some(())
    }

    /// The running instance's slot `slot`, as its register encoding, where the lane holds the
    /// instance-state rules (`globals`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn wasm_instance_slot(&mut self, _stage: &mut Concrete<Arenas>, slot: u32) -> Option<u64> {
        let globals = self.globals?;
        // SAFETY: the context is the running lane's, which `row_frame` took it from.
        let value = unsafe {
            crate::dispatch_fast::wasm_instance::wasm_instance_slot(globals.context, slot)
        }?;
        Some(value.to_bits())
    }

    /// The 16 bytes of the vector `register` holds, where the lane holds the vector rules (`vectors`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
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
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn vector_constant(&mut self, stage: &mut Concrete<Arenas>, constant: Constant) -> Option<[u8; 16]> {
        let vectors = self.vectors?;
        let (word, _) = <Self as Frame<Concrete<Arenas>>>::constant(self, stage, constant);
        // SAFETY: as for `vector`.
        unsafe {
            crate::dispatch_fast::wasm_instance::wasm_vector_read(
                vectors.context,
                Value::from_bits(word),
            )
        }
    }

    /// Define `register` with the vector `bytes` in a fresh cell, answering its word.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn set_vector(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        register: Register,
        bytes: [u8; 16],
    ) -> Option<u64> {
        let vectors = self.vectors?;
        // SAFETY: as for `vector`.
        let value = unsafe {
            crate::dispatch_fast::wasm_instance::wasm_vector_alloc(vectors.context, bytes)
        }?;
        self.registers.set(register, value);
        Some(value.to_bits())
    }

    /// The bytes of the function's memory, where the row addresses them directly (`memory`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn direct_memory(&mut self) -> Option<&mut [u8]> {
        let (bytes, length) = self.memory?;
        if length == 0 {
            return Some(Default::default());
        }
        // SAFETY: `bytes` is the memory the view resolved in this lane run, `length` bytes long; the
        // frame holds no other borrow of it.
        Some(unsafe { std::slice::from_raw_parts_mut(bytes, length) })
    }

    /// The bytes of the Wasm memory value in `register`, resolved through the lane context
    /// (`wasm_memory_of`), and its index type. A memory the lane cannot address leaves the row.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn wasm_memory(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        register: Register,
    ) -> Option<(&mut [u8], bool)> {
        let WasmMemories { context } = self.memories?;
        // SAFETY: the context is the running lane's, live for the row's step.
        let (bytes, length, wide) = unsafe {
            super::super::host_reads::wasm_memory_of(context, self.registers.get(register))
        }?;
        if length == 0 {
            return Some((Default::default(), wide));
        }
        // SAFETY: `bytes` is the memory the value names in this lane run, `length` bytes long; the
        // frame holds no other borrow of it.
        Some((
            unsafe { std::slice::from_raw_parts_mut(bytes, length) },
            wide,
        ))
    }

    /// The page size of the Wasm memory value in `register`, through the lane context.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn wasm_memory_page_bits(&mut self, _stage: &mut Concrete<Arenas>, register: Register) -> Option<u32> {
        let WasmMemories { context } = self.memories?;
        // SAFETY: the context is the running lane's, live for the row's step.
        unsafe {
            super::super::host_reads::wasm_memory_page_bits_of(
                context,
                self.registers.get(register),
            )
        }
    }
}
