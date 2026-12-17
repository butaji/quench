//! Isolate the process-wide fallback in its own test executable.
use quench_runtime::{Host, MemoryPolicy, SystemHost, host::set_default_collection_boundary};
use std::sync::atomic::{AtomicUsize, Ordering};

struct ExplicitHost(Option<MemoryPolicy>);

impl Host for ExplicitHost {
    fn write_line(&mut self, _: &str) {}
    fn clock_millis(&mut self) -> f64 {
        0.0
    }
    fn at_collection_boundary(&mut self, policy: MemoryPolicy) {
        self.0 = Some(policy);
    }
}

#[test]
fn only_hosts_without_a_collection_policy_use_the_process_default() {
    static CALLS: AtomicUsize = AtomicUsize::new(0);
    let mut host = SystemHost;
    host.at_collection_boundary(MemoryPolicy::Throughput);
    set_default_collection_boundary(|_| {
        CALLS.fetch_add(1, Ordering::Relaxed);
    });
    set_default_collection_boundary(|_| panic!("replaced the first hook"));
    host.at_collection_boundary(MemoryPolicy::Throughput);
    host.at_collection_boundary(MemoryPolicy::MemoryFirst);

    let mut explicit = ExplicitHost(None);
    explicit.at_collection_boundary(MemoryPolicy::MemoryFirst);
    assert!(matches!(explicit.0, Some(MemoryPolicy::MemoryFirst)));
    assert_eq!(CALLS.load(Ordering::Relaxed), 2);
}
