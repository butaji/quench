//! The facts a base body's publication takes out of the body: its Stable facts.

use super::*;

impl Body {
    /// The Stable facts a base body folded, taken out of the body, which its publication subscribes.
    pub(crate) fn take_stable(&mut self) -> quench_runtime::vm::engine_types::StableFacts {
        use quench_runtime::vm::engine_types::StableFacts;
        StableFacts {
            globals: std::mem::take(&mut self.stable),
            holders: std::mem::take(&mut self.holders),
            chains: std::mem::take(&mut self.chains),
            instanceofs: std::mem::take(&mut self.instanceofs),
            layouts: std::mem::take(&mut self.layouts),
            slots: std::mem::take(&mut self.slot_types),
            shapes: std::mem::take(&mut self.shapes),
            sites: std::mem::take(&mut self.sites),
            integrity: std::mem::take(&mut self.integrity),
            ..Default::default()
        }
    }
}
