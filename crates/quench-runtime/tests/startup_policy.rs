//! This test owns the process-wide defaults in its own executable.
use host::resident_pages::{NativeCompilation, select_memory_policy_for};
use quench_runtime::{Host, MemoryPolicy, SystemHost, host};
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

#[test]
fn selection_is_stable_and_preserves_embedding_boundaries() {
    static EVENTS: AtomicUsize = AtomicUsize::new(0);
    host::set_default_phase_end(|phase| {
        assert_eq!(phase, host::PhaseEnd::RealmBuilt);
        assert_eq!(EVENTS.fetch_add(1, SeqCst), 0);
    });
    host::set_default_native_compilation_boundary(|edge| {
        let index = match edge {
            NativeCompilation::Before => 1,
            NativeCompilation::After => 2,
        };
        assert_eq!(EVENTS.fetch_add(1, SeqCst), index);
    });
    host::set_default_collection_boundary(|policy| {
        assert_eq!(policy, MemoryPolicy::MemoryFirst);
        assert_eq!(EVENTS.fetch_add(1, SeqCst), 3);
    });
    let policy = select_memory_policy_for(MemoryPolicy::MemoryFirst);
    assert_eq!(policy, MemoryPolicy::MemoryFirst);
    assert_eq!(select_memory_policy_for(MemoryPolicy::Throughput), policy);
    host::phase_end(host::PhaseEnd::RealmBuilt);
    let mut host = SystemHost;
    host.before_native_compilation();
    host.after_native_compilation();
    host.at_collection_boundary(policy);
    assert_eq!(EVENTS.load(SeqCst), 4);
}
