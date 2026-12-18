use super::*;
use std::sync::mpsc;

const REGISTRATION_DEADLINE: Duration = Duration::from_secs(2);
const WORKER_TIMEOUT_NS: i64 = 5_000_000_000;
const INFINITE_TIMEOUT_NS: i64 = -1;
const SPURIOUS_WAKE_OBSERVATION: Duration = Duration::from_millis(10);
const EXPIRING_TIMEOUT_NS: i64 = 1_000_000;

/// One waiter's wait on word 0: a Wasm wait, or the JavaScript waiter's when `javascript`.
fn wait_on_word(
    memory: &SharedMemory,
    javascript: bool,
    load: MemoryLoad,
    expected: WasmValue,
    timeout: i64,
) -> Result<WaitResult, WasmTrap> {
    if !javascript {
        return memory.wait(load, 0, expected, timeout);
    }
    memory
        .0
        .fixed_view()
        .wait(0, load.width(), 0, None)
        .map(|result| match result {
            crate::shared_backing::WaitResult::Ok => WaitResult::Notified,
            _ => panic!("the JavaScript waiter must be notified"),
        })
        .map_err(|_| WasmTrap::OutOfBoundsMemory)
}

/// Spawns the lifecycle's two waiters: a Wasm wait with a timeout, and a JavaScript wait
/// without one, each sending its result on `sender`.
fn spawn_waiters<'scope, 'env>(
    scope: &'scope std::thread::Scope<'scope, 'env>,
    memory: &'env SharedMemory,
    sender: &mpsc::Sender<Result<WaitResult, WasmTrap>>,
) -> Vec<std::thread::ScopedJoinHandle<'scope, ()>> {
    [
        (MemoryLoad::I32Load, WasmValue::I32(0), WORKER_TIMEOUT_NS),
        (MemoryLoad::I64Load, WasmValue::I64(0), INFINITE_TIMEOUT_NS),
    ]
    .into_iter()
    .enumerate()
    .map(|(index, (load, expected, timeout))| {
        let sender = sender.clone();
        scope.spawn(move || {
            let result = wait_on_word(memory, index != 0, load, expected, timeout);
            sender.send(result).unwrap()
        })
    })
    .collect()
}

/// Whether both waiters register on `memory` before the registration deadline.
fn waiters_register(memory: &SharedMemory) -> bool {
    let started = crate::clock::host_instant();
    loop {
        if memory.0.waiter_count() == 2 {
            return true;
        }
        if started.elapsed() >= REGISTRATION_DEADLINE {
            return false;
        }
        std::thread::yield_now();
    }
}

/// An expiring wait on a zeroed word times out.
fn assert_expiring_wait_times_out(memory: &SharedMemory) {
    memory.lock()[0] = 0;
    assert_eq!(
        memory.wait(
            MemoryLoad::I32Load,
            0,
            WasmValue::I32(0),
            EXPIRING_TIMEOUT_NS
        ),
        Ok(WaitResult::TimedOut)
    );
    assert_eq!(memory.0.waiter_count(), 0);
}

#[test]
fn waiter_registration_notification_and_timeout_share_one_lifecycle() {
    let memory = SharedMemory::new(crate::wasm::memory::LinearBytes::heap(vec![0; 32]));
    let (sender, receiver) = mpsc::channel();
    std::thread::scope(|scope| {
        let handles = spawn_waiters(scope, &memory, &sender);
        let registered = waiters_register(&memory);
        let spurious = receiver.recv_timeout(SPURIOUS_WAKE_OBSERVATION);
        // A byte write is not a notification, and waking must not recompare
        // the expected word after the waiter has already registered.
        memory.lock()[0] = 1;
        let changed_word = receiver.recv_timeout(SPURIOUS_WAKE_OBSERVATION);
        let wrong_address = memory.notify(8, u32::MAX);
        let zero_count = memory.notify(0, 0);
        let first_count = memory.0.fixed_view().notify(0, 1);
        let first_result = receiver.recv_timeout(REGISTRATION_DEADLINE);
        let second_count = memory.notify(0, u32::MAX);
        let second_result = receiver.recv_timeout(REGISTRATION_DEADLINE);
        // Release even a failed infinite-wait test before joining its worker.
        memory.notify(0, u32::MAX).unwrap();
        for handle in handles {
            handle.join().unwrap();
        }
        assert!(registered);
        assert_eq!(spurious, Err(mpsc::RecvTimeoutError::Timeout));
        assert_eq!(changed_word, Err(mpsc::RecvTimeoutError::Timeout));
        assert_eq!(wrong_address, Ok(0));
        assert_eq!(zero_count, Ok(0));
        assert_eq!(first_count, Ok(1));
        assert_eq!(second_count, Ok(1));
        assert_eq!(first_result, Ok(Ok(WaitResult::Notified)));
        assert_eq!(second_result, Ok(Ok(WaitResult::Notified)));
    });
    assert_eq!(memory.0.waiter_count(), 0);
    assert_expiring_wait_times_out(&memory);
}
