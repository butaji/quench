use super::{
    JIT_MAX_MAPPED_BYTES, JitArtifactKind, JitCodeCacheBudget,
    WASM_JIT_MAX_BASELINE_MAPPED_BYTES, WASM_JIT_MAX_TIER_MAPPED_BYTES, WASM_JIT_MAX_TIER_ROOTS,
};

#[test]
fn wasm_module_admission_depends_only_on_accumulated_work() {
    use super::{JitTierManager, WasmModuleCompile as Policy};
    let mut tiers = JitTierManager::Empty;
    let Policy::AfterWork(threshold) = Policy::ADAPTIVE else { unreachable!() };
    assert!(!tiers.note_wasm_module_work(threshold - 1, Policy::ADAPTIVE));
    assert!(!tiers.note_wasm_module_work(0, Policy::ADAPTIVE));
    assert!(tiers.note_wasm_module_work(1, Policy::ADAPTIVE));
    assert!(tiers.note_wasm_module_work(u32::MAX, Policy::ADAPTIVE));
    assert!(!tiers.note_wasm_module_work(1, Policy::RootsOnly));
    assert!(Policy::EAGER.due(1));
}

#[test]
fn shared_jit_cache_budget_tracks_mixed_artifacts() {
    let mut cache = JitCodeCacheBudget::default();
    assert!(cache.retain(JitArtifactKind::WasmTierRoot, 128 * 1024));
    assert!(cache.retain(JitArtifactKind::WasmTierRoot, 256 * 1024));
    assert_eq!(cache.artifacts, 2);
    assert_eq!(cache.mapped_bytes, 384 * 1024);

    cache.release(JitArtifactKind::WasmTierRoot, 1, 256 * 1024);
    assert_eq!(cache.artifacts, 1);
    assert_eq!(cache.mapped_bytes, 128 * 1024);

    // An eager module artifact larger than the shared ceiling is admitted against its
    // own, and leaves the tiers' allowance as it was.
    assert!(cache.retain(JitArtifactKind::BaselineWasm, JIT_MAX_MAPPED_BYTES + 1));
    assert_eq!((cache.artifacts, cache.mapped_bytes), (1, 128 * 1024));
    assert!(cache.can_retain(JitArtifactKind::WasmTierRoot, 128 * 1024));
    assert!(!cache.can_retain(
        JitArtifactKind::BaselineWasm,
        WASM_JIT_MAX_BASELINE_MAPPED_BYTES - JIT_MAX_MAPPED_BYTES
    ));
    cache.release(JitArtifactKind::BaselineWasm, 1, JIT_MAX_MAPPED_BYTES + 1);
    assert!(cache.can_retain(
        JitArtifactKind::BaselineWasm,
        WASM_JIT_MAX_BASELINE_MAPPED_BYTES
    ));
}

#[test]
fn shared_jit_cache_enforces_each_tier_limit() {
    let mut cache = JitCodeCacheBudget::default();
    for _ in 0..WASM_JIT_MAX_TIER_ROOTS {
        assert!(cache.retain(JitArtifactKind::WasmTierRoot, 0));
    }
    assert!(!cache.can_retain(JitArtifactKind::WasmTierRoot, 0));
    assert!(!cache.can_retain(
        JitArtifactKind::WasmTierRoot,
        WASM_JIT_MAX_TIER_MAPPED_BYTES + 1
    ));
    assert_eq!(cache.artifacts, WASM_JIT_MAX_TIER_ROOTS);
    // Full tiers do not hold back an eager module artifact.
    assert!(cache.can_retain(JitArtifactKind::BaselineWasm, 0));
}

#[test]
fn jit_tier_manager_rejects_cross_frontend_state_for_one_program() {
    let mut tiers = super::JitTierManager::default();
    assert!(tiers.wasm_mut_or_default(3).is_none());
    assert!(tiers.wasm_mut_or_default(4).is_none());
    assert_eq!(tiers.wasm_values().count(), 0);

    let mut wasm_tiers = super::JitTierManager::default();
    assert!(wasm_tiers.wasm_mut_or_default(4).is_some());
    assert_eq!(wasm_tiers.wasm_values().count(), 1);
}

