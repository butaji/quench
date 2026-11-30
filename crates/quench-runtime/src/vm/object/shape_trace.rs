//! Counts of created shapes by label, reported at exit when the memory profile is on.

use std::sync::Mutex;
use std::sync::OnceLock;

static CREATED: OnceLock<Mutex<std::collections::HashMap<String, u64>>> = OnceLock::new();

pub(super) fn record(label: String) {
    let created = CREATED.get_or_init(|| {
        // SAFETY: `report` is a plain function that outlives the process.
        unsafe { libc::atexit(report) };
        Mutex::new(std::collections::HashMap::new())
    });
    if let Ok(mut created) = created.lock() {
        *created.entry(label).or_default() += 1;
    }
}

extern "C" fn report() {
    let Some(created) = CREATED.get() else { return };
    let Ok(created) = created.lock() else { return };
    let mut rows: Vec<_> = created.iter().collect();
    rows.sort_unstable_by(|left, right| right.1.cmp(left.1));
    eprintln!("QUENCH_SHAPE_TRACE created={}", rows.iter().map(|(_, count)| **count).sum::<u64>());
    for (label, count) in rows.iter().take(20) {
        eprintln!("  shape {count:>9} {label}");
    }
}
