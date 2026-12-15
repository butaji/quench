//! The prototype chains a cached fact rests on: a cache holds its dependent on the layouts of the chain it read, so a
//! change to any link of that chain retires the dependent, and so the entries resting on it.

use super::*;
use crate::vm::cache_dependents::ClearOnRetire;

impl Vm {
    /// `hold_chain` of the whole chain from `prototype` to its end; `false` past `u8::MAX` links or where a link is no
    /// object.
    pub(in crate::vm) fn hold_chain_to_end(
        &mut self,
        prototype: Value,
        dependent: &std::rc::Rc<ClearOnRetire>,
    ) -> bool {
        match self.chain_depth(prototype) {
            Some(depth) => self.hold_chain(prototype, depth, dependent),
            None => false,
        }
    }

    /// `hold_chain` for a cache that reads the chain without marking it: every one of the `depth` links from
    /// `prototype` must be a watched prototype already; `false` where one is not.
    pub(in crate::vm) fn watched_hold_chain(
        &self,
        prototype: Value,
        depth: u8,
        dependent: &std::rc::Rc<ClearOnRetire>,
    ) -> bool {
        let mut subjects =
            smallvec::SmallVec::<[u32; crate::heap::INHERITED_FIELD_CACHE_MAX_DEPTH]>::new();
        let mut link = prototype;
        for _ in 0..depth {
            let Some(object) = self.heap.object(link) else {
                return false;
            };
            if !self.heap.object_was_used_as_prototype(link) {
                return false;
            }
            let Some(subject) = object.watched_subject(&self.heap.extras_arena) else {
                return false;
            };
            subjects.push(subject);
            link = object.proto();
        }
        let code: std::rc::Rc<dyn crate::code_dependencies::DependentCode> = dependent.clone();
        self.heap.dependencies().hold_layouts(&subjects, &code)
    }

    /// The links of the chain from `prototype` to its end; `None` past `u8::MAX` or where a
    /// link is no object.
    fn chain_depth(&self, prototype: Value) -> Option<u8> {
        let mut depth = 0u8;
        let mut link = prototype;
        while !link.is_null() {
            link = self.heap.object(link)?.proto();
            depth = depth.checked_add(1)?;
        }
        Some(depth)
    }

    /// Holds fact-table entry `entry` under `subjects`, whose change clears it.
    pub(in crate::vm) fn hold_fact(&self, entry: u32, subjects: &[u32]) {
        if let Some(store) = self.proof.symbol_load.store_handle() {
            self.heap.dependencies().prove_fact(store, entry, subjects);
        }
    }
}
