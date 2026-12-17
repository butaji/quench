//! Polling a live activation must observe its own interrupt owner.
use quench_runtime::ExecutionInterrupt;
use quench_runtime::staged::{Concrete, poll::context_poll};
use std::ptr::NonNull;
use std::sync::atomic::AtomicBool;

fn clear(owner: &ExecutionInterrupt) -> bool {
    let slot = NonNull::from(owner.attention_flag());
    let address = std::ptr::from_ref::<NonNull<AtomicBool>>(&slot) as usize as u64;
    context_poll(&mut Concrete::new(), address, ()).is_some()
}

#[test]
fn attention_is_local_and_termination_survives_tier_up() {
    let outer = ExecutionInterrupt::default();
    let inner = ExecutionInterrupt::default();
    outer.request_tier_up();
    assert!(!clear(&outer));
    assert!(clear(&inner));
    inner.request_termination();
    outer.clear_tier_up();
    assert!(clear(&outer));
    assert!(!clear(&inner));
    inner.request_tier_up();
    inner.clear_tier_up();
    assert!(!clear(&inner));
}

#[test]
fn another_thread_can_interrupt_a_running_poll() {
    let owner = ExecutionInterrupt::default();
    let handle = owner.clone();
    assert!(clear(&owner));
    let sender = std::thread::spawn(move || handle.request_termination());
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while clear(&owner) {
        assert!(std::time::Instant::now() < deadline);
        std::hint::spin_loop();
    }
    sender.join().unwrap();
    assert!(owner.is_termination_requested());
}
