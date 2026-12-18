//! Waiter lifecycle belongs to the linear-memory backing, independently of VM frames.

use super::memory::{MemoryLoad, MemoryStorage, SharedMemory};
use super::{WasmTrap, WasmValue};
use crate::shared_backing::memory_order;
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub(crate) enum WaitResult {
    Notified = 0,
    NotEqual = 1,
    TimedOut = 2,
}

impl MemoryStorage {
    /// Waiting needs a backing store other agents can notify; an unshared
    /// memory still checks the access before it traps.
    pub(crate) fn wait(
        &self,
        load: MemoryLoad,
        address: u64,
        expected: WasmValue,
        timeout: i64,
    ) -> Result<WaitResult, WasmTrap> {
        match self {
            Self::Unshared(_) => {
                let _order = memory_order();
                load.read_atomic(&self.lock(), address)?;
                Err(WasmTrap::WaitOnUnsharedMemory)
            }
            Self::Shared(memory) => memory.wait(load, address, expected, timeout),
        }
    }

    /// An unshared memory has no waiters to wake.
    pub(crate) fn notify(&self, address: u64, count: u32) -> Result<u32, WasmTrap> {
        match self {
            Self::Unshared(_) => {
                let _order = memory_order();
                MemoryLoad::I32Load.read_atomic(&self.lock(), address)?;
                Ok(0)
            }
            Self::Shared(memory) => memory.notify(address, count),
        }
    }
}

impl SharedMemory {
    pub(crate) fn wait(
        &self,
        load: MemoryLoad,
        address: u64,
        expected: WasmValue,
        timeout: i64,
    ) -> Result<WaitResult, WasmTrap> {
        // Validate Wasm alignment/bounds before entering the common waiter protocol.
        // Shared memories only grow, so the checked address remains accessible.
        {
            let _order = memory_order();
            load.read_atomic(&self.lock(), address)?;
        }
        let expected = match expected {
            WasmValue::I32(value) => u64::from(u32::from_ne_bytes(value.to_le_bytes())),
            WasmValue::I64(value) => u64::from_ne_bytes(value.to_le_bytes()),
            _ => unreachable!("validated atomic wait operand"),
        };
        let timeout = (timeout >= 0).then(|| Duration::from_nanos(timeout as u64));
        match self
            .0
            .wait(address as usize, load.width(), expected, timeout)
        {
            Ok(crate::shared_backing::WaitResult::Ok) => Ok(WaitResult::Notified),
            Ok(crate::shared_backing::WaitResult::NotEqual) => Ok(WaitResult::NotEqual),
            Ok(crate::shared_backing::WaitResult::TimedOut) => Ok(WaitResult::TimedOut),
            Ok(crate::shared_backing::WaitResult::Cancelled) => {
                unreachable!("Wasm wait has no cancellation hook")
            }
            Err(crate::shared_backing::AccessError::Waiters) => Err(WasmTrap::TooManyWaiters),
            Err(_) => Err(WasmTrap::OutOfBoundsMemory),
        }
    }

    pub(crate) fn notify(&self, address: u64, count: u32) -> Result<u32, WasmTrap> {
        {
            let _order = memory_order();
            MemoryLoad::I32Load.read_atomic(&self.lock(), address)?;
        }
        self.0
            .notify(address as usize, count as usize)
            .map(|count| count as u32)
            .map_err(|_| WasmTrap::OutOfBoundsMemory)
    }
}

#[cfg(test)]
#[path = "wait/tests.rs"]
mod tests;
