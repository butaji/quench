//! One process policy, shared by every frontend. Embedders retain their own hooks.

use super::{allocator, at_native_compilation, at_phase_end, release_at_collection};
use crate::{MemoryPolicy, host};

/// The process's memory policy, selected once: `MemoryPolicy::default()` unless an explicit
/// frontend policy (such as Lua's `--no-jit` MemoryFirst) runs first.
static PROCESS_MEMORY_POLICY: std::sync::OnceLock<MemoryPolicy> = std::sync::OnceLock::new();

/// The policy this process selected, once `select_memory_policy` or `select_memory_policy_for`
/// has run.
#[cfg_attr(
    not(all(target_os = "linux", target_arch = "x86_64")),
    allow(dead_code)
)]
pub(crate) fn process_memory_policy() -> Option<MemoryPolicy> {
    PROCESS_MEMORY_POLICY.get().copied()
}

/// Selects the process's memory policy once using `policy`, applying allocator tuning and
/// default collection/compilation boundary hooks.
pub fn select_memory_policy_for(policy: MemoryPolicy) -> MemoryPolicy {
    *PROCESS_MEMORY_POLICY.get_or_init(|| {
        allocator::apply(policy);
        register_default_boundaries();
        policy
    })
}

/// Selects the process's memory policy once: the default.
pub fn select_memory_policy() -> MemoryPolicy {
    select_memory_policy_for(MemoryPolicy::default())
}

/// Return allocator pages after the runtime has sampled the collection.
pub fn default_collection_boundary(policy: MemoryPolicy) {
    release_at_collection(policy.returns_pages_at_collections());
    quench_alloc::release_empty_pages();
}

fn register_default_boundaries() {
    host::set_default_collection_boundary(default_collection_boundary);
    host::set_default_native_compilation_boundary(at_native_compilation);
    host::set_default_phase_end(at_phase_end);
}

/// The executable installs this hook in its preinit array. Registration must
/// precede the first release because it determines which pages can leave.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub extern "C" fn fault_only_touched_pages() {
    super::map_touched_pages_only();
    super::release_read_only_pages_at_start();
    register_default_boundaries();
    super::quench_pages_registered();
}
