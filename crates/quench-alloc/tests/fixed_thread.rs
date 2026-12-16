#![cfg(target_os = "linux")]

use quench_alloc::run_on_fixed_stack;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

#[test]
fn joined_thread_releases_its_stack_for_the_next_call() {
    let runs = Arc::new(AtomicUsize::new(0));
    for expected in 1..=2 {
        let count = runs.clone();
        let finished = run_on_fixed_stack(
            c"fixed-stack",
            1 << 20,
            Box::new(move || {
                count.fetch_add(1, Ordering::Relaxed);
            }),
        );
        assert!(matches!(finished, Ok(true)));
        assert_eq!(runs.load(Ordering::Relaxed), expected);
    }
}
