//! Atomic access layouts derive from one table; byte rules remain in memory.rs.

use crate::wasm::unsupported::WasmUnsupported;
use crate::bytecode::Register;
use super::memory::{MemoryLoad, MemoryStorage, MemoryStore};
use super::numeric::select_tag;
use super::{WasmTrap, WasmType, WasmValue};
use crate::shared_backing::memory_order;
use crate::staged::wasm_emit;

pub(crate) fn fence() {
    let _order = memory_order();
    std::sync::atomic::fence(std::sync::atomic::Ordering::SeqCst);
}

#[derive(Clone, Copy, Debug)]
#[repr(u16)]
pub(crate) enum AtomicInput {
    Memory,
    Address,
    Value,
    Auxiliary,
}

#[derive(Clone, Copy, Debug)]
enum AtomicKind {
    Load,
    Store,
    Modify(super::integer::I64BinaryOperator),
    Exchange,
    CompareExchange,
    Wait,
    Notify,
}

impl AtomicKind {
    fn input_count(self) -> u16 {
        (match self {
            Self::Load => AtomicInput::Address,
            Self::Store | Self::Modify(_) | Self::Exchange | Self::Notify => AtomicInput::Value,
            Self::CompareExchange | Self::Wait => AtomicInput::Auxiliary,
        }) as u16
            + 1
    }
    fn returns_value(self) -> bool {
        !matches!(self, Self::Store)
    }
}

#[derive(Clone, Copy)]
struct AtomicLayout {
    kind: AtomicKind,
    load: MemoryLoad,
    store: MemoryStore,
}

macro_rules! atomic_accesses {
    ($($name:ident, $kind:expr, $load:ident, $store:ident;)+) => {
        #[derive(Clone, Copy, Debug)]
        #[repr(u32)]
        pub(crate) enum AtomicOperator { $($name,)+ }
        impl AtomicOperator {
            const ALL: &'static [Self] = &[$(Self::$name,)+];
            pub(crate) fn from_tag(tag: u32) -> Option<Self> { select_tag(Self::ALL, tag) }
            fn from_wasm(op: &wasmparser::Operator<'_>) -> Option<(Self, wasmparser::MemArg)> {
                match op { $(wasmparser::Operator::$name { memarg } => Some((Self::$name, *memarg)),)+ _ => None }
            }
            fn layout(self) -> AtomicLayout {
                match self { $(Self::$name => AtomicLayout { kind: $kind, load: MemoryLoad::$load, store: MemoryStore::$store },)+ }
            }
            pub(crate) fn input_count(self) -> u16 { self.layout().kind.input_count() }
            pub(crate) fn value_type(self) -> WasmType { self.layout().store.value_type() }
            pub(crate) fn returns_value(self) -> bool { self.layout().kind.returns_value() }
            pub(crate) fn auxiliary_type(self) -> WasmType {
                match self.layout().kind { AtomicKind::Wait => WasmType::I64, _ => self.value_type() }
            }
        }
    }
}

use super::integer::I64BinaryOperator;
atomic_accesses! {
    I32AtomicLoad, AtomicKind::Load, I32Load, I32Store;
    I64AtomicLoad, AtomicKind::Load, I64Load, I64Store;
    I32AtomicLoad8U, AtomicKind::Load, I32Load8U, I32Store8;
    I32AtomicLoad16U, AtomicKind::Load, I32Load16U, I32Store16;
    I64AtomicLoad8U, AtomicKind::Load, I64Load8U, I64Store8;
    I64AtomicLoad16U, AtomicKind::Load, I64Load16U, I64Store16;
    I64AtomicLoad32U, AtomicKind::Load, I64Load32U, I64Store32;
    I32AtomicStore, AtomicKind::Store, I32Load, I32Store;
    I64AtomicStore, AtomicKind::Store, I64Load, I64Store;
    I32AtomicStore8, AtomicKind::Store, I32Load8U, I32Store8;
    I32AtomicStore16, AtomicKind::Store, I32Load16U, I32Store16;
    I64AtomicStore8, AtomicKind::Store, I64Load8U, I64Store8;
    I64AtomicStore16, AtomicKind::Store, I64Load16U, I64Store16;
    I64AtomicStore32, AtomicKind::Store, I64Load32U, I64Store32;
    I32AtomicRmwAdd, AtomicKind::Modify(I64BinaryOperator::Add), I32Load, I32Store;
    I64AtomicRmwAdd, AtomicKind::Modify(I64BinaryOperator::Add), I64Load, I64Store;
    I32AtomicRmw8AddU, AtomicKind::Modify(I64BinaryOperator::Add), I32Load8U, I32Store8;
    I32AtomicRmw16AddU, AtomicKind::Modify(I64BinaryOperator::Add), I32Load16U, I32Store16;
    I64AtomicRmw8AddU, AtomicKind::Modify(I64BinaryOperator::Add), I64Load8U, I64Store8;
    I64AtomicRmw16AddU, AtomicKind::Modify(I64BinaryOperator::Add), I64Load16U, I64Store16;
    I64AtomicRmw32AddU, AtomicKind::Modify(I64BinaryOperator::Add), I64Load32U, I64Store32;
    I32AtomicRmwSub, AtomicKind::Modify(I64BinaryOperator::Subtract), I32Load, I32Store;
    I64AtomicRmwSub, AtomicKind::Modify(I64BinaryOperator::Subtract), I64Load, I64Store;
    I32AtomicRmw8SubU, AtomicKind::Modify(I64BinaryOperator::Subtract), I32Load8U, I32Store8;
    I32AtomicRmw16SubU, AtomicKind::Modify(I64BinaryOperator::Subtract), I32Load16U, I32Store16;
    I64AtomicRmw8SubU, AtomicKind::Modify(I64BinaryOperator::Subtract), I64Load8U, I64Store8;
    I64AtomicRmw16SubU, AtomicKind::Modify(I64BinaryOperator::Subtract), I64Load16U, I64Store16;
    I64AtomicRmw32SubU, AtomicKind::Modify(I64BinaryOperator::Subtract), I64Load32U, I64Store32;
    I32AtomicRmwAnd, AtomicKind::Modify(I64BinaryOperator::And), I32Load, I32Store;
    I64AtomicRmwAnd, AtomicKind::Modify(I64BinaryOperator::And), I64Load, I64Store;
    I32AtomicRmw8AndU, AtomicKind::Modify(I64BinaryOperator::And), I32Load8U, I32Store8;
    I32AtomicRmw16AndU, AtomicKind::Modify(I64BinaryOperator::And), I32Load16U, I32Store16;
    I64AtomicRmw8AndU, AtomicKind::Modify(I64BinaryOperator::And), I64Load8U, I64Store8;
    I64AtomicRmw16AndU, AtomicKind::Modify(I64BinaryOperator::And), I64Load16U, I64Store16;
    I64AtomicRmw32AndU, AtomicKind::Modify(I64BinaryOperator::And), I64Load32U, I64Store32;
    I32AtomicRmwOr, AtomicKind::Modify(I64BinaryOperator::Or), I32Load, I32Store;
    I64AtomicRmwOr, AtomicKind::Modify(I64BinaryOperator::Or), I64Load, I64Store;
    I32AtomicRmw8OrU, AtomicKind::Modify(I64BinaryOperator::Or), I32Load8U, I32Store8;
    I32AtomicRmw16OrU, AtomicKind::Modify(I64BinaryOperator::Or), I32Load16U, I32Store16;
    I64AtomicRmw8OrU, AtomicKind::Modify(I64BinaryOperator::Or), I64Load8U, I64Store8;
    I64AtomicRmw16OrU, AtomicKind::Modify(I64BinaryOperator::Or), I64Load16U, I64Store16;
    I64AtomicRmw32OrU, AtomicKind::Modify(I64BinaryOperator::Or), I64Load32U, I64Store32;
    I32AtomicRmwXor, AtomicKind::Modify(I64BinaryOperator::Xor), I32Load, I32Store;
    I64AtomicRmwXor, AtomicKind::Modify(I64BinaryOperator::Xor), I64Load, I64Store;
    I32AtomicRmw8XorU, AtomicKind::Modify(I64BinaryOperator::Xor), I32Load8U, I32Store8;
    I32AtomicRmw16XorU, AtomicKind::Modify(I64BinaryOperator::Xor), I32Load16U, I32Store16;
    I64AtomicRmw8XorU, AtomicKind::Modify(I64BinaryOperator::Xor), I64Load8U, I64Store8;
    I64AtomicRmw16XorU, AtomicKind::Modify(I64BinaryOperator::Xor), I64Load16U, I64Store16;
    I64AtomicRmw32XorU, AtomicKind::Modify(I64BinaryOperator::Xor), I64Load32U, I64Store32;
    I32AtomicRmwXchg, AtomicKind::Exchange, I32Load, I32Store;
    I64AtomicRmwXchg, AtomicKind::Exchange, I64Load, I64Store;
    I32AtomicRmw8XchgU, AtomicKind::Exchange, I32Load8U, I32Store8;
    I32AtomicRmw16XchgU, AtomicKind::Exchange, I32Load16U, I32Store16;
    I64AtomicRmw8XchgU, AtomicKind::Exchange, I64Load8U, I64Store8;
    I64AtomicRmw16XchgU, AtomicKind::Exchange, I64Load16U, I64Store16;
    I64AtomicRmw32XchgU, AtomicKind::Exchange, I64Load32U, I64Store32;
    I32AtomicRmwCmpxchg, AtomicKind::CompareExchange, I32Load, I32Store;
    I64AtomicRmwCmpxchg, AtomicKind::CompareExchange, I64Load, I64Store;
    I32AtomicRmw8CmpxchgU, AtomicKind::CompareExchange, I32Load8U, I32Store8;
    I32AtomicRmw16CmpxchgU, AtomicKind::CompareExchange, I32Load16U, I32Store16;
    I64AtomicRmw8CmpxchgU, AtomicKind::CompareExchange, I64Load8U, I64Store8;
    I64AtomicRmw16CmpxchgU, AtomicKind::CompareExchange, I64Load16U, I64Store16;
    I64AtomicRmw32CmpxchgU, AtomicKind::CompareExchange, I64Load32U, I64Store32;
    MemoryAtomicNotify, AtomicKind::Notify, I32Load, I32Store;
    MemoryAtomicWait32, AtomicKind::Wait, I32Load, I32Store;
    MemoryAtomicWait64, AtomicKind::Wait, I64Load, I64Store;
}

fn integer_bits(value: WasmValue) -> u64 {
    match value {
        WasmValue::I32(value) => u64::from(value as u32),
        WasmValue::I64(value) => value as u64,
        _ => unreachable!("validated atomic integer type"),
    }
}

impl AtomicOperator {
    pub(crate) fn apply(
        self,
        memory: &MemoryStorage,
        address: u64,
        value: Option<WasmValue>,
        replacement: Option<WasmValue>,
    ) -> Result<Option<WasmValue>, WasmTrap> {
        let layout = self.layout();
        if let Some(signalled) = signal(layout, memory, address, value, replacement) {
            return signalled;
        }
        let width = layout.load.width();
        let _order = memory_order();
        let mut bytes = memory.lock();
        let loaded = layout.load.read_atomic(&bytes, address)?;
        let mask = u64::MAX >> ((std::mem::size_of::<u64>() - width) * u8::BITS as usize);
        if let Some(updated) = updated_value(layout.kind, loaded, value, replacement, mask)? {
            let bits = integer_bits(updated);
            let value = match layout.store.value_type() {
                WasmType::I32 => WasmValue::I32(bits as i32),
                WasmType::I64 => WasmValue::I64(bits as i64),
                _ => unreachable!("atomic store type"),
            };
            layout.store.write(&mut bytes, address, value)?;
        }
        Ok(layout.kind.returns_value().then_some(loaded))
    }
}

/// Notify and wait act on the waiter queue, not the bytes, so they answer before any byte access.
fn signal(
    layout: AtomicLayout,
    memory: &MemoryStorage,
    address: u64,
    value: Option<WasmValue>,
    replacement: Option<WasmValue>,
) -> Option<Result<Option<WasmValue>, WasmTrap>> {
    match layout.kind {
        AtomicKind::Notify => Some(
            memory
                .notify(address, integer_bits(value.expect("notify count")) as u32)
                .map(|count| Some(WasmValue::I32(count as i32))),
        ),
        AtomicKind::Wait => {
            let WasmValue::I64(timeout) = replacement.expect("wait timeout") else {
                unreachable!("validated timeout type")
            };
            Some(
                memory
                    .wait(
                        layout.load,
                        address,
                        value.expect("wait expected value"),
                        timeout,
                    )
                    .map(|result| Some(WasmValue::I32(result as i32))),
            )
        }
        _ => None,
    }
}

/// The value an atomic access writes back, if any.
fn updated_value(
    kind: AtomicKind,
    loaded: WasmValue,
    value: Option<WasmValue>,
    replacement: Option<WasmValue>,
    mask: u64,
) -> Result<Option<WasmValue>, WasmTrap> {
    Ok(match kind {
        AtomicKind::Wait | AtomicKind::Notify => unreachable!("handled before byte mutation"),
        AtomicKind::Load => None,
        AtomicKind::Store | AtomicKind::Exchange => value,
        AtomicKind::Modify(op) => Some(op.evaluate(
            integer_bits(loaded) as i64,
            integer_bits(value.expect("atomic value operand")) as i64,
        )?),
        AtomicKind::CompareExchange => (integer_bits(loaded)
            == (integer_bits(value.expect("atomic expected operand")) & mask))
            .then_some(replacement.expect("atomic replacement operand")),
    })
}

impl super::Lowering<'_> {
    pub(super) fn atomic_operator(
        &mut self,
        operator: &wasmparser::Operator<'_>,
    ) -> Result<bool, crate::Diagnostic> {
        if matches!(operator, wasmparser::Operator::AtomicFence) {
            if self.path != super::Reachability::Dead {
                self.emit_emission(wasm_emit::atomic_fence())?;
            }
            return Ok(true);
        }
        let Some((operator, arg)) = AtomicOperator::from_wasm(operator) else {
            return Ok(false);
        };
        self.memories.get(arg.memory as usize).ok_or_else(|| {
            crate::Diagnostic::unsupported(self.name, WasmUnsupported::MemoryOutOfBounds)
        })?;
        if self.path == super::Reachability::Dead {
            return Ok(true);
        }
        self.emit_atomic_access(operator, arg)?;
        Ok(true)
    }

    fn emit_atomic_access(
        &mut self,
        operator: AtomicOperator,
        arg: wasmparser::MemArg,
    ) -> Result<(), crate::Diagnostic> {
        let guest_count = operator.input_count() - 1;
        for _ in 0..guest_count {
            self.pop()?;
        }
        let result = Register::from_raw(self.depth);
        // Preserve guest inputs until the complete window has read them.
        self.depth = result.raw() + guest_count;
        let memory = self.atomic_window_memory(arg.memory, result.offset(guest_count))?;
        let address = self.push()?;
        let offset = self.scalar_constant(WasmValue::I64(arg.offset as i64))?;
        self.emit_emission(wasm_emit::memory_address(address, result, memory, offset))?;
        for index in 1..guest_count {
            let target = self.push()?;
            self.emit_emission(wasm_emit::move_register(target, result.offset(index)))?;
        }
        self.emit_emission(wasm_emit::atomic_access(
            result,
            memory,
            operator.input_count(),
            operator as u32,
        ))?;
        self.depth = result.raw();
        if operator.returns_value() {
            self.push()?;
        }
        Ok(())
    }

    /// The memory binding at `window`, an atomic access's first input: a binding a register
    /// already holds moves there, so the inputs after it are the window's own.
    fn atomic_window_memory(
        &mut self,
        index: u32,
        window: crate::bytecode::Register,
    ) -> Result<crate::bytecode::Register, crate::Diagnostic> {
        let memory = self.memory_binding(index)?;
        if memory == window {
            return Ok(memory);
        }
        let moved = self.push()?;
        debug_assert_eq!(
            moved, window,
            "the window's first input follows its guest inputs"
        );
        self.emit_emission(wasm_emit::move_register(moved, memory))?;
        Ok(moved)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wasm::memory::SharedMemory;
    use std::sync::Arc;

    #[test]
    fn atomic_accesses_preserve_critical_sections_and_cross_memory_order() {
        assert_serial_read_modify_writes();
        assert_cross_memory_order();
    }

    fn i32_shared_memory() -> Arc<SharedMemory> {
        Arc::new(SharedMemory::new(crate::wasm::memory::LinearBytes::heap(
            vec![0; std::mem::size_of::<i32>()],
        )))
    }

    fn assert_serial_read_modify_writes() {
        let shared = i32_shared_memory();
        let memory = MemoryStorage::Shared(shared.clone());
        let mut observed = std::thread::scope(|scope| {
            let handles: Vec<_> = (0..4)
                .map(|_| {
                    let memory = MemoryStorage::Shared(shared.clone());
                    scope.spawn(move || {
                        (0..100)
                            .map(|_| {
                                AtomicOperator::I32AtomicRmwAdd
                                    .apply(&memory, 0, Some(WasmValue::I32(1)), None)
                                    .unwrap()
                                    .unwrap()
                            })
                            .collect::<Vec<_>>()
                    })
                })
                .collect();
            handles
                .into_iter()
                .flat_map(|handle| handle.join().unwrap())
                .map(integer_bits)
                .collect::<Vec<_>>()
        });
        observed.sort_unstable();
        assert_eq!(observed, (0..400).collect::<Vec<_>>());
        assert_eq!(
            AtomicOperator::I32AtomicLoad
                .apply(&memory, 0, None, None)
                .unwrap(),
            Some(WasmValue::I32(400))
        );
    }

    fn assert_cross_memory_order() {
        let first = i32_shared_memory();
        let second = i32_shared_memory();
        let results = cross_memory_reads(&first, &second);
        for (first, second) in results[0].iter().zip(&results[1]) {
            assert_ne!(
                (first, second),
                (&Some(WasmValue::I32(0)), &Some(WasmValue::I32(0)))
            );
        }
    }

    /// Two threads each store then read the other memory, in lockstep epochs.
    fn cross_memory_reads(
        first: &Arc<SharedMemory>,
        second: &Arc<SharedMemory>,
    ) -> Vec<Vec<Option<WasmValue>>> {
        let epoch = std::sync::Barrier::new(3);
        std::thread::scope(|scope| {
            let handles: Vec<_> = [(first, second), (second, first)]
                .into_iter()
                .map(|(own, other)| {
                    let epoch = &epoch;
                    scope.spawn(move || store_then_read(own, other, epoch))
                })
                .collect();
            reset_both_memories(first, second, &epoch);
            handles
                .into_iter()
                .map(|handle| handle.join().unwrap())
                .collect::<Vec<_>>()
        })
    }

    fn store_then_read(
        own: &Arc<SharedMemory>,
        other: &Arc<SharedMemory>,
        epoch: &std::sync::Barrier,
    ) -> Vec<Option<WasmValue>> {
        let own = MemoryStorage::Shared(own.clone());
        let other = MemoryStorage::Shared(other.clone());
        let mut reads = Vec::new();
        for _ in 0..100 {
            epoch.wait();
            AtomicOperator::I32AtomicStore
                .apply(&own, 0, Some(WasmValue::I32(1)), None)
                .unwrap();
            reads.push(
                AtomicOperator::I32AtomicLoad
                    .apply(&other, 0, None, None)
                    .unwrap(),
            );
            epoch.wait();
        }
        reads
    }

    /// The coordinating thread clears both memories at the start of each round.
    fn reset_both_memories(
        first: &Arc<SharedMemory>,
        second: &Arc<SharedMemory>,
        epoch: &std::sync::Barrier,
    ) {
        for _ in 0..100 {
            for memory in [first, second] {
                AtomicOperator::I32AtomicStore
                    .apply(
                        &MemoryStorage::Shared(memory.clone()),
                        0,
                        Some(WasmValue::I32(0)),
                        None,
                    )
                    .unwrap();
            }
            epoch.wait();
            epoch.wait();
        }
    }
}
