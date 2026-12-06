//! The validity cells of prototype chains: a fact holds the cell of the chain it walked, and a
//! change to any link of that chain retires it.

use super::*;

impl Vm {
    /// The validity cell of the `depth` prototypes from `prototype` (`heap::ChainCell`), each
    /// marked a prototype first: it holds while none of them changes its layout (shape,
    /// prototype link, integrity, recorded descriptors) or dies, whatever other prototypes do.
    /// `None` where one has no subject, so no proof is recorded for that chain.
    pub(in crate::vm) fn chain_cell(
        &mut self,
        prototype: Value,
        depth: u8,
    ) -> Option<crate::heap::ChainCell> {
        let subjects = self.core.heap.chain_subjects(prototype, depth)?;
        Some(self.core.heap.dependencies().chain_cell(&subjects))
    }

    /// `chain_cell` for a proof made without marking: every one of the `depth` links from
    /// `prototype` must be a watched prototype already; `None` where one is not.
    pub(in crate::vm) fn watched_chain_cell(
        &self,
        prototype: Value,
        depth: u8,
    ) -> Option<crate::heap::ChainCell> {
        let mut subjects =
            smallvec::SmallVec::<[u32; crate::heap::INHERITED_FIELD_CACHE_MAX_DEPTH]>::new();
        let mut link = prototype;
        for _ in 0..depth {
            let object = self.core.heap.object(link)?;
            if !object.was_used_as_prototype() {
                return None;
            }
            subjects.push(object.watched_subject()?);
            link = object.proto();
        }
        Some(self.core.heap.dependencies().chain_cell(&subjects))
    }

    /// `chain_cell` of the whole chain from `prototype` to its end; `None` past `u8::MAX`
    /// links or where a link is no object.
    #[quench_macros::test_visible]
    pub(in crate::vm) fn chain_cell_to_end(
        &mut self,
        prototype: Value,
    ) -> Option<crate::heap::ChainCell> {
        let depth = self.chain_depth(prototype)?;
        self.chain_cell(prototype, depth)
    }

    /// The links of the chain from `prototype` to its end; `None` past `u8::MAX` or where a
    /// link is no object.
    fn chain_depth(&self, prototype: Value) -> Option<u8> {
        let mut depth = 0u8;
        let mut link = prototype;
        while !link.is_null() {
            link = self.core.heap.object(link)?.proto();
            depth = depth.checked_add(1)?;
        }
        Some(depth)
    }

    /// Makes the data dependency `dependency` retire when a link of the whole chain from
    /// `start` (itself included) changes its layout or dies, each marked a prototype first
    /// (`Dependencies::hold_layouts`); `false` where a link has no subject or a table is full.
    pub fn hold_chain_layouts(
        &mut self,
        start: Value,
        dependency: &std::rc::Rc<dyn crate::code_dependencies::DependentCode>,
    ) -> bool {
        let Some(subjects) = self
            .chain_depth(start)
            .and_then(|depth| self.core.heap.chain_subjects(start, depth))
        else {
            return false;
        };
        self.core
            .heap
            .dependencies()
            .hold_layouts(&subjects, dependency)
    }

    /// Holds fact-table entry `entry` under `subjects`, whose change clears it.
    pub(in crate::vm) fn hold_fact(&self, entry: u32, subjects: &[u32]) {
        if let Some(store) = self.shape_proofs.symbol_load_proofs.store_handle() {
            self.core
                .heap
                .dependencies()
                .prove_fact(store, entry, subjects);
        }
    }
}
