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
