//! ProgramStore: the VM-wide executable-code budget.

use super::*;

/// The least an artifact holds in the code zone.
pub(super) const JIT_MIN_ARTIFACT_BYTES: usize = crate::vm::engine_types::CODE_GRANULE;

#[derive(Clone, Copy)]
pub(super) enum JitArtifactKind {
    BaselineWasm,
    JsFunction,
    WasmTierRoot,
}

/// One VM-local executable-code budget for the JavaScript, Wasm tier and eager
/// compiled-program artifacts. Tier-kind limits and the JS and Wasm tiers' aggregate
/// capacity are admitted and accounted together here; eager module artifacts have their own
/// ceiling (`WASM_JIT_MAX_BASELINE_MAPPED_BYTES`).
#[derive(Default)]
pub(super) struct JitCodeCacheBudget {
    /// The JavaScript and Wasm tier artifacts, which share `JIT_MAX_ARTIFACTS` and
    /// `JIT_MAX_MAPPED_BYTES`.
    pub(super) artifacts: usize,
    pub(super) mapped_bytes: usize,
    /// Eager Wasm module artifacts, bounded apart (`WASM_JIT_MAX_BASELINE_MAPPED_BYTES`).
    pub(super) baseline_artifacts: usize,
    pub(super) baseline_mapped_bytes: usize,
    pub(super) js_functions: usize,
    pub(super) js_mapped_bytes: usize,
    pub(super) wasm_tier_roots: usize,
    pub(super) wasm_tier_mapped_bytes: usize,
}

impl JitCodeCacheBudget {
    pub(super) fn can_retain(&self, kind: JitArtifactKind, mapped_bytes: usize) -> bool {
        let (count, bytes, max_count, max_bytes) = match kind {
            JitArtifactKind::BaselineWasm => {
                return self.baseline_mapped_bytes.saturating_add(mapped_bytes)
                    <= WASM_JIT_MAX_BASELINE_MAPPED_BYTES;
            }
            JitArtifactKind::JsFunction => (
                self.js_functions,
                self.js_mapped_bytes,
                JS_JIT_MAX_FUNCTIONS,
                JS_JIT_MAX_MAPPED_BYTES,
            ),
            JitArtifactKind::WasmTierRoot => (
                self.wasm_tier_roots,
                self.wasm_tier_mapped_bytes,
                WASM_JIT_MAX_TIER_ROOTS,
                WASM_JIT_MAX_TIER_MAPPED_BYTES,
            ),
        };
        count < max_count
            && bytes.saturating_add(mapped_bytes) <= max_bytes
            && self.artifacts < JIT_MAX_ARTIFACTS
            && self.mapped_bytes.saturating_add(mapped_bytes) <= JIT_MAX_MAPPED_BYTES
    }

    pub(super) fn retain(&mut self, kind: JitArtifactKind, mapped_bytes: usize) -> bool {
        if !self.can_retain(kind, mapped_bytes) {
            return false;
        }
        if matches!(kind, JitArtifactKind::BaselineWasm) {
            self.baseline_artifacts += 1;
            self.baseline_mapped_bytes += mapped_bytes;
            return true;
        }
        self.artifacts += 1;
        self.mapped_bytes += mapped_bytes;
        match kind {
            JitArtifactKind::BaselineWasm => {}
            JitArtifactKind::JsFunction => {
                self.js_functions += 1;
                self.js_mapped_bytes += mapped_bytes;
            }
            JitArtifactKind::WasmTierRoot => {
                self.wasm_tier_roots += 1;
                self.wasm_tier_mapped_bytes += mapped_bytes;
            }
        }
        true
    }

    pub(super) fn release(&mut self, kind: JitArtifactKind, artifacts: usize, mapped_bytes: usize) {
        if matches!(kind, JitArtifactKind::BaselineWasm) {
            self.baseline_artifacts = self.baseline_artifacts.saturating_sub(artifacts);
            self.baseline_mapped_bytes = self.baseline_mapped_bytes.saturating_sub(mapped_bytes);
            return;
        }
        self.artifacts = self.artifacts.saturating_sub(artifacts);
        self.mapped_bytes = self.mapped_bytes.saturating_sub(mapped_bytes);
        match kind {
            JitArtifactKind::BaselineWasm => {}
            JitArtifactKind::JsFunction => {
                self.js_functions = self.js_functions.saturating_sub(artifacts);
                self.js_mapped_bytes = self.js_mapped_bytes.saturating_sub(mapped_bytes);
            }
            JitArtifactKind::WasmTierRoot => {
                self.wasm_tier_roots = self.wasm_tier_roots.saturating_sub(artifacts);
                self.wasm_tier_mapped_bytes =
                    self.wasm_tier_mapped_bytes.saturating_sub(mapped_bytes);
            }
        }
    }
}
