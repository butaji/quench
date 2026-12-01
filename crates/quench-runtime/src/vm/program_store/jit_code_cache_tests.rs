use super::{
    JIT_MAX_ARTIFACTS, JIT_MAX_MAPPED_BYTES, JS_JIT_MAX_FUNCTIONS, JS_JIT_MAX_MAPPED_BYTES,
    JitArtifactKind, JitCodeCacheBudget, WASM_JIT_MAX_BASELINE_MAPPED_BYTES,
    WASM_JIT_MAX_TIER_MAPPED_BYTES, WASM_JIT_MAX_TIER_ROOTS,
};
use crate::vm::tier_policy::TierRows;

#[test]
fn wasm_module_compiles_whole_once_its_work_or_time_says_it_runs_long() {
    use super::WasmModuleCompile as Policy;
    let policy = Policy::ADAPTIVE;
    assert!(!policy.due(1, std::time::Duration::ZERO));
    assert!(!policy.due(policy.work - 1, policy.after / 2));
    assert!(policy.due(policy.work, std::time::Duration::ZERO));
    assert!(policy.due(1, policy.after));
    assert!(Policy::EAGER.due(1, std::time::Duration::ZERO));
    assert!(!Policy::NEVER.due(u32::MAX - 1, std::time::Duration::MAX / 2));
}

#[test]
fn shared_jit_cache_budget_tracks_mixed_artifacts() {
    let mut cache = JitCodeCacheBudget::default();
    assert!(cache.retain(JitArtifactKind::JsFunction, 128 * 1024));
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
    assert!(cache.can_retain(JitArtifactKind::JsFunction, 128 * 1024));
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
    for _ in 0..JS_JIT_MAX_FUNCTIONS {
        assert!(cache.retain(JitArtifactKind::JsFunction, 0));
    }
    assert!(!cache.can_retain(JitArtifactKind::JsFunction, 0));
    assert!(!cache.can_retain(JitArtifactKind::JsFunction, JS_JIT_MAX_MAPPED_BYTES + 1));

    for _ in 0..WASM_JIT_MAX_TIER_ROOTS {
        assert!(cache.retain(JitArtifactKind::WasmTierRoot, 0));
    }
    assert!(!cache.can_retain(JitArtifactKind::WasmTierRoot, 0));
    assert!(!cache.can_retain(
        JitArtifactKind::WasmTierRoot,
        WASM_JIT_MAX_TIER_MAPPED_BYTES + 1
    ));
    assert_eq!(cache.artifacts, JIT_MAX_ARTIFACTS);
    // Full tiers do not hold back an eager module artifact.
    assert!(cache.can_retain(JitArtifactKind::BaselineWasm, 0));
}

#[test]
fn jit_tier_manager_rejects_cross_frontend_state_for_one_program() {
    let mut tiers = super::JitTierManager::default();
    assert!(tiers.js_insert(3, super::JsTierState::Unsupported));
    assert!(tiers.wasm_mut_or_default(3).is_none());
    assert!(tiers.wasm_mut_or_default(4).is_none());
    assert!(matches!(tiers.js(3), Some(super::JsTierState::Unsupported)));
    assert_eq!(tiers.js_values().count(), 1);
    assert_eq!(tiers.wasm_values().count(), 0);

    let mut wasm_tiers = super::JitTierManager::default();
    assert!(wasm_tiers.wasm_mut_or_default(4).is_some());
    assert!(!wasm_tiers.js_insert(3, super::JsTierState::Unsupported));
    assert_eq!(wasm_tiers.wasm_values().count(), 1);
    assert_eq!(
        wasm_tiers.note_js_entry(TierRows::Measured.table(), 3, true, true, 0, true),
        super::JsEntryStep::Count
    );
}

#[test]
fn jit_tier_manager_owns_frontend_promotion_transitions() {
    let mut js_tiers = super::JitTierManager::default();
    let first = js_tiers.note_js_entry(TierRows::Measured.table(), 1, true, true, 0, true);
    assert_eq!(first, super::JsEntryStep::PromoteAndCompile);
    assert!(matches!(
        js_tiers.js(1),
        Some(super::JsTierState::PromotionPending)
    ));

    let mut wasm_tiers = super::JitTierManager::default();
    for _ in 1..TierRows::Measured.table().wasm.promotion_entries {
        assert!(!wasm_tiers.note_wasm_entry(TierRows::Measured.table(), 2, false));
    }
    assert!(wasm_tiers.note_wasm_entry(TierRows::Measured.table(), 2, false));
    assert!(!wasm_tiers.note_wasm_entry(TierRows::Measured.table(), 2, false));
    assert!(matches!(
        wasm_tiers.wasm(2),
        Some(super::WasmTierState::Attempted)
    ));
}
