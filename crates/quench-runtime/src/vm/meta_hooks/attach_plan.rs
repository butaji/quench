//! Memoized attachment plans (`AttachPlan`) for metatable attachment and overwrite fast paths.

use super::super::property_key::PropertyKey;
use super::super::*;
use super::MetaHook;
use quench_rows::SlotIndex;
use smallvec::SmallVec;

/// The attachment plans a VM keeps (`MetaHookState::attach_plans`).
pub(super) const ATTACH_PLANS: usize = 64;

/// The named slots an attachment plan answers the retained-`nil` purge for (`AttachPlan`).
const NIL_CANDIDATES: usize = 8;

/// Bit rotation applied to `meta_from` when indexing `attach_plans` (`AttachPlan::index`).
const ATTACH_PLAN_HASH_SHIFT: u32 = 3;

/// `setmetatable(t, m)` of a table `t` of shape `from` to a metatable `m` of shape `meta_from`
/// whose only hook is a table `__index`: `m` moved to `meta_to` (its mark, or unchanged if marked),
/// `t` to `to` (or kept `from` while overwriting existing `metatable_slot`), and `t` took `m`'s
/// `index_slot` as its prototype. Shapes never change meaning, and it holds no `Value` for GC.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::vm) struct AttachPlan {
    pub(in crate::vm) from: quench_edge::ShapeId,
    pub(in crate::vm) meta_from: quench_edge::ShapeId,
    pub(in crate::vm) to: quench_edge::ShapeId,
    pub(in crate::vm) meta_to: quench_edge::ShapeId,
    pub(in crate::vm) index_slot: quench_rows::SlotIndex,
    /// Existing metatable slot on `from` when overwriting a metatable, else `None` to append one.
    pub(in crate::vm) metatable_slot: Option<quench_rows::SlotIndex>,
    /// The named data slots of `from` (`NIL_CANDIDATES` at most, else `None`): the only slots of
    /// `target` whose `nil` the attachment may retain or purge (`Vm::purge_by_plan`).
    pub(in crate::vm) nil_candidates: Option<([(u32, Atom); NIL_CANDIDATES], u8)>,
}

impl AttachPlan {
    /// The cache line of the plan for `from` and `meta_from`.
    pub(in crate::vm) fn index(
        from: quench_edge::ShapeId,
        meta_from: quench_edge::ShapeId,
    ) -> usize {
        (from.index() ^ meta_from.index().rotate_left(ATTACH_PLAN_HASH_SHIFT)) % ATTACH_PLANS
    }
}

impl Vm {
    fn plan_target_shape(&self, target: Value) -> Option<quench_edge::ShapeId> {
        if self.heap.object_was_used_as_prototype(target) {
            return None;
        }
        let data = self.heap.ordinary_object(target)?;
        let can_attach = data.proto().is_null() || self.has_metatable(data);
        can_attach
            .then_some(data.shape())
            .filter(|shape| !self.shapes[shape.index()].facts.is_dictionary())
    }

    /// The shapes an attachment plan is keyed by (`AttachPlan`): `target` as a non-dictionary
    /// ordinary non-prototype table (fresh or with an existing metatable slot), and `descriptor`
    /// as a distinct non-dictionary ordinary object, while no write of `__index` was seen.
    pub(super) fn attach_plan_inputs(
        &self,
        target: Value,
        descriptor: Value,
    ) -> Option<(quench_edge::ShapeId, quench_edge::ShapeId)> {
        if self.atom.meta_hooks.index_mutated || target.to_bits() == descriptor.to_bits() {
            return None;
        }
        let from = self.plan_target_shape(target)?;
        let meta_from = self.heap.ordinary_object(descriptor)?.shape();
        (!self.shapes[meta_from.index()].facts.is_dictionary()).then_some((from, meta_from))
    }

    /// Attaches `descriptor` to `target` by the memoized plan for `inputs` when `descriptor`'s
    /// `__index` holds an ordinary watched prototype table.
    pub(super) fn attach_by_plan(
        &mut self,
        target: Value,
        descriptor: Value,
        inputs: (quench_edge::ShapeId, quench_edge::ShapeId),
    ) -> Option<AttachPlan> {
        let (from, meta_from) = inputs;
        let plan = self.atom.meta_hooks.attach_plans[AttachPlan::index(from, meta_from)]
            .filter(|plan| plan.from == from && plan.meta_from == meta_from)?;
        let proto = self.plan_descriptor_prototype(descriptor, plan.index_slot)?;
        if plan.meta_to != meta_from {
            self.heap.property_add(descriptor, Value::TRUE, plan.meta_to);
        }
        match plan.metatable_slot {
            Some(slot) => self.write_existing_metatable_slot(target, slot, descriptor),
            None => self.heap.property_add(target, descriptor, plan.to),
        }
        self.heap
            .object_mutation(target)
            .expect("target checked as an ordinary object")
            .set_prototype(proto);
        Some(plan)
    }

    fn plan_descriptor_prototype(&self, descriptor: Value, index_slot: SlotIndex) -> Option<Value> {
        let proto = self
            .heap
            .ordinary_object(descriptor)
            .and_then(|data| self.slot_data_value(data, index_slot))?;
        self.heap
            .ordinary_object(proto)
            .is_some_and(|obj| {
                obj.was_used_as_prototype(&self.heap.extras_arena)
                    && obj.watched_subject(&self.heap.extras_arena).is_some()
            })
            .then_some(proto)
    }

    /// `purge_shadowing_undefined_properties` of a table attached by `plan`: skips immediately
    /// when `target` holds no `undefined`, else checks each retained-`nil` candidate slot.
    pub(super) fn purge_by_plan(&mut self, target: Value, plan: AttachPlan) -> bool {
        let Some(data) = self.heap.ordinary_object(target) else {
            return false;
        };
        if !self.heap.may_hold_undefined_value(data) {
            return true;
        }
        let Some((candidates, count)) = plan.nil_candidates else {
            return false;
        };
        let mut retained: SmallVec<[Atom; NIL_CANDIDATES]> = SmallVec::new();
        for &(slot, atom) in &candidates[..usize::from(count)] {
            if self.heap.property_get(data, slot as usize).is_some_and(Value::is_undefined) {
                if self.chain_may_define(target, atom) {
                    return false;
                }
                retained.push(atom);
            }
        }
        for atom in retained {
            self.note_nil_retained_on_object(target, atom);
        }
        true
    }

    fn plan_target_transition(
        &self,
        from: quench_edge::ShapeId,
        to: quench_edge::ShapeId,
        target_data: &Object,
    ) -> Option<Option<SlotIndex>> {
        if to == from {
            self.own_metatable_slot(target_data).map(Some)
        } else {
            self.shape_appends_one_slot(from, to).then_some(None)
        }
    }

    fn plan_only_index_slot(
        &self,
        meta_from: quench_edge::ShapeId,
        meta_to: quench_edge::ShapeId,
    ) -> Option<SlotIndex> {
        let index_atom = self.meta_hook_atom(MetaHook::Index)?;
        let index_slot = self.shape_slot(meta_to, index_atom)?;
        let valid = self.shape_slot(meta_from, index_atom) == Some(index_slot)
            && (meta_to == meta_from || self.shape_appends_one_slot(meta_from, meta_to))
            && self.shape_hooks_only_index(meta_from);
        valid.then_some(index_slot)
    }

    /// Memoizes a qualifying `set_meta_descriptor` transition under `(from, meta_from)`.
    pub(super) fn keep_attach_plan(
        &mut self,
        target: Value,
        descriptor: Value,
        inputs: (quench_edge::ShapeId, quench_edge::ShapeId),
        proto: Value,
    ) {
        if proto.is_null() || self.heap.ordinary_object(proto).is_none() {
            return;
        }
        let (Some(target_data), Some(meta_data)) = (
            self.heap.ordinary_object(target),
            self.heap.ordinary_object(descriptor),
        ) else {
            return;
        };
        let (from, meta_from) = inputs;
        let (to, meta_to) = (target_data.shape(), meta_data.shape());
        let Some(metatable_slot) = self.plan_target_transition(from, to, target_data) else {
            return;
        };
        let Some(index_slot) = self.plan_only_index_slot(meta_from, meta_to) else {
            return;
        };
        let plan = AttachPlan {
            from,
            meta_from,
            to,
            meta_to,
            index_slot,
            metatable_slot,
            nil_candidates: self.nil_candidates(from),
        };
        self.atom.meta_hooks.attach_plans[AttachPlan::index(from, meta_from)] = Some(plan);
    }

    /// The named data slots of a table of `shape` whose `nil` an attachment retains
    /// (`undefined_named_atoms_unordered`), with their names: `None` past `NIL_CANDIDATES`.
    fn nil_candidates(
        &self,
        shape: quench_edge::ShapeId,
    ) -> Option<([(u32, Atom); NIL_CANDIDATES], u8)> {
        let mut found: SmallVec<[(u32, Atom); NIL_CANDIDATES]> = SmallVec::new();
        self.visit_shape_entries(shape, |key, slot| {
            if let PropertyKey::String(atom) = key
                && !self.is_internal_property_name(atom)
                && self
                    .shape_slot_attributes(shape, SlotIndex::from_word(slot))
                    .and_then(ShapeAttributes::data)
                    .is_some()
            {
                found.push((slot, atom));
            }
        });
        if found.len() > NIL_CANDIDATES {
            return None;
        }
        let mut candidates = [(0, Atom::from_raw(0)); NIL_CANDIDATES];
        candidates[..found.len()].copy_from_slice(&found);
        Some((candidates, found.len() as u8))
    }

    /// Whether `__index` is the only hook name among `shape`'s keys: a metatable of the shape has
    /// no hook but `__index`, whatever its slots hold.
    fn shape_hooks_only_index(&self, shape: quench_edge::ShapeId) -> bool {
        let mut only_index = true;
        self.visit_shape_entries(shape, |key, _| {
            if let PropertyKey::String(atom) = key
                && self.meta_hook_of_atom(atom).is_some_and(|hook| hook != MetaHook::Index)
            {
                only_index = false;
            }
        });
        only_index
    }
}
