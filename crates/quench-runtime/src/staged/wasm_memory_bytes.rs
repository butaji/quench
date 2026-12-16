//! The interpreter's access to linear memory over bytes: `MemoryLoad::read` and `MemoryStore::write`
//! check and move a scalar, lane or vector access through the staged rules (`Access`,
//! `wasm_memory_vector`).

use super::wasm_machine::{ConcreteBytes, ConcreteMemory};
use super::wasm_memory::Access;
use super::wasm_memory_vector::{load_lane, load_vector, store_vector};
use crate::wasm::memory::{MemoryLoad, MemoryStore};
use crate::{WasmTrap, WasmType, WasmValue};

impl MemoryLoad {
    /// The value at `address` of `bytes`: out of bounds traps. A scalar load is the staged access
    /// (`Access::read`); a v128 load is `load_vector`; the other vector loads widen, splat or zero
    /// the staged lane (`load_lane`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn read(self, bytes: &[u8], address: u64) -> Result<WasmValue, WasmTrap> {
        if matches!(self, MemoryLoad::V128Load) {
            return load_vector(&mut ConcreteBytes { memory: bytes }, address, 0, None)
                .map(WasmValue::V128);
        }
        let Some(access) = Access::of_load(self) else {
            let word = load_lane(
                &mut ConcreteBytes { memory: bytes },
                self.width(),
                address,
                0,
                None,
            )?;
            return Ok(self.vector_of_word(word));
        };
        access.read(bytes, address)
    }
}

impl MemoryStore {
    /// Write `value` at `address` of `bytes`: out of bounds traps before any byte changes. A scalar
    /// store is the staged access (`Access::write`); a v128 store is `store_vector`.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn write(self, bytes: &mut [u8], address: u64, value: WasmValue) -> Result<(), WasmTrap> {
        if self.value_type() == WasmType::V128 {
            let WasmValue::V128(word) = value else {
                unreachable!("decoded store type")
            };
            return store_vector(
                &mut ConcreteMemory { memory: bytes },
                address,
                0,
                word,
                None,
            );
        }
        Access::of_store(self).write(bytes, address, value)
    }
}
