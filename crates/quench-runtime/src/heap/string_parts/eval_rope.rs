//! Unflattened ASCII `JsString` construction over heap ropes, `Parts` records, and shared views.

use super::Held;
use super::super::string_record::StringRecord;
use super::super::*;
use crate::vm::wtf16::{MAX_PARTS, Part, Units};

/// Maximum nodes visited when constructing a temporary unflattened `JsString` rope for `eval`.
const MAX_EVAL_ROPE_NODES: usize = 64;
/// Inline traversal stack capacity when converting a heap rope record to a temporary `JsString`.
const ROPE_BUILD_INLINE_STACK: usize = 16;

enum RopeBuildStep {
    Visit(u32),
    Number(f64),
    Join,
}

impl Heap {
    /// Builds an unflattened ASCII `JsString` rope over `value`'s leaves without flattening
    /// heap rope or `Parts` records, sharing large flat leaves and their views.
    pub(crate) fn unflattened_ascii_rope_js_string(&self, value: Value) -> Option<JsString> {
        let record_id = value.direct_string_index()?;
        if super::super::small_strings::small_string_local(record_id).is_some() {
            return None;
        }
        // SAFETY: a string Value's record is live while the Value is reachable.
        let record = *unsafe { self.string_records.get_live(record_id) };
        if !(record.is_parts() || (record.is_rope() && record.ascii())) {
            return None;
        }
        let mut steps = smallvec::SmallVec::<[RopeBuildStep; ROPE_BUILD_INLINE_STACK]>::new();
        let mut built = smallvec::SmallVec::<[JsString; ROPE_BUILD_INLINE_STACK]>::new();
        steps.push(RopeBuildStep::Visit(record_id));
        let mut visited = 0usize;
        while let Some(step) = steps.pop() {
            visited += usize::from(matches!(step, RopeBuildStep::Visit(_)));
            if visited > MAX_EVAL_ROPE_NODES
                || !self.step_eval_rope_build(step, &mut steps, &mut built)
            {
                return None;
            }
        }
        (built.len() == 1).then(|| built.pop()).flatten()
    }

    fn step_eval_rope_build(
        &self,
        step: RopeBuildStep,
        steps: &mut smallvec::SmallVec<[RopeBuildStep; ROPE_BUILD_INLINE_STACK]>,
        built: &mut smallvec::SmallVec<[JsString; ROPE_BUILD_INLINE_STACK]>,
    ) -> bool {
        match step {
            RopeBuildStep::Visit(id) => self.visit_eval_rope_node(id, steps, built),
            RopeBuildStep::Number(number) => {
                let mut text = crate::number_to_string::Short::new();
                crate::number_to_string::write(number, &mut text);
                built.push(JsString::from_ascii_bytes(text.as_slice()));
                true
            }
            RopeBuildStep::Join => {
                let (Some(right), Some(left)) = (built.pop(), built.pop()) else {
                    return false;
                };
                built.push(JsString::from_rope_halves(&left, &right));
                true
            }
        }
    }

    fn visit_eval_rope_node(
        &self,
        id: u32,
        steps: &mut smallvec::SmallVec<[RopeBuildStep; ROPE_BUILD_INLINE_STACK]>,
        built: &mut smallvec::SmallVec<[JsString; ROPE_BUILD_INLINE_STACK]>,
    ) -> bool {
        if let Some(local) = super::super::small_strings::small_string_local(id) {
            // SAFETY: every small string reachable from a live parent is live.
            let Units::Ascii(bytes) = unsafe { self.small_string_text(local) }.units() else {
                return false;
            };
            built.push(JsString::from_ascii_bytes(bytes));
            return true;
        }
        // SAFETY: only the live root and its live children enter `steps`.
        let record = *unsafe { self.string_records.get_live(id) };
        if let Some((left, right)) = record.rope_halves() {
            steps.push(RopeBuildStep::Join);
            steps.push(RopeBuildStep::Visit(right));
            steps.push(RopeBuildStep::Visit(left));
            return true;
        }
        if let Some(slot) = record.held_slot() {
            return self.push_parts_steps(slot, steps);
        }
        let Some(leaf) = self.flat_ascii_leaf_js_string(record) else {
            return false;
        };
        built.push(leaf);
        true
    }

    fn push_parts_steps(
        &self,
        slot: u32,
        steps: &mut smallvec::SmallVec<[RopeBuildStep; ROPE_BUILD_INLINE_STACK]>,
    ) -> bool {
        let table = self.string_parts.borrow();
        let Some(Held::Parts(parts)) = table.get(slot) else {
            return false;
        };
        let parts = *parts;
        drop(table);
        let mut items = smallvec::SmallVec::<[Part; MAX_PARTS]>::new();
        items.extend(parts.each());
        if items.is_empty() {
            return false;
        }
        for _ in 1..items.len() {
            steps.push(RopeBuildStep::Join);
        }
        for part in items.into_iter().rev() {
            steps.push(match part {
                Part::Text(child) => RopeBuildStep::Visit(child),
                Part::Number(number) => RopeBuildStep::Number(number),
            });
        }
        true
    }

    /// Returns a zero-copy `JsString` for a flat ASCII record when it or its view owner holds
    /// an owned run of at least `ROPE_SHARED_LEAF_MIN_BYTES`.
    ///
    /// # Safety
    /// `record` and any view owner it references must be live in `self.string_records`.
    pub(in crate::heap) unsafe fn shared_flat_ascii_js_string(
        &self,
        record: StringRecord,
    ) -> Option<JsString> {
        if !record.is_flat() || !record.ascii() {
            return None;
        }
        if let Some(owner_id) = record.view_owner() {
            // SAFETY: caller ensures `record` and its view owner are live.
            return unsafe { self.shared_view_leaf_js_string(record, owner_id) };
        }
        let text = record.text();
        if (text.len as usize) < super::super::string_arena::ROPE_SHARED_LEAF_MIN_BYTES {
            return None;
        }
        let shared = self.string_arenas.ascii_leaf(text);
        Some(JsString::from_shared_leaf(&shared))
    }

    unsafe fn shared_view_leaf_js_string(
        &self,
        record: StringRecord,
        owner_id: u32,
    ) -> Option<JsString> {
        // SAFETY: caller ensures `owner_id` names a live record.
        let owner = *unsafe { self.string_records.get_live(owner_id) };
        let owner_text = owner.text();
        if !owner.is_flat()
            || !owner.ascii()
            || owner.view_owner().is_some()
            || (owner_text.len as usize) < super::super::string_arena::ROPE_SHARED_LEAF_MIN_BYTES
        {
            return None;
        }
        let offset = record.text().run.checked_sub(owner_text.run)? as usize;
        if offset.checked_add(record.len())? > owner.len() {
            return None;
        }
        let shared = self.string_arenas.ascii_leaf(owner_text);
        Some(JsString::from_shared_leaf(&shared).substring(offset..offset + record.len()))
    }

    fn flat_ascii_leaf_js_string(&self, record: StringRecord) -> Option<JsString> {
        if !record.is_flat() || !record.ascii() {
            return None;
        }
        // SAFETY: `record` is live in the rope being traversed.
        if let Some(shared) = unsafe { self.shared_flat_ascii_js_string(record) } {
            return Some(shared);
        }
        let Units::Ascii(bytes) = self.string_arenas.text(record.text()) else {
            return None;
        };
        Some(JsString::from_ascii_bytes(bytes))
    }
}
