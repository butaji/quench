//! The member plans of plain objects: the enumerable data members of one (shape, prototype)
//! pair, derived on its first object and kept while its prototype chain holds
//! (`Vm::json_plain_members`).


use super::*;
use quench_edge::ShapeId;
use crate::vm::cache_dependents::HeldCache;

impl Vm {
    /// The members of `value`'s (shape, prototype), derived on the first object of it: its
    /// enumerable string-keyed data properties in order, when it lacks `toJSON` and no
    /// property may be an accessor (whose kind a shape alone does not decide). The plan, or its
    /// refusal, is held on the chain of the prototype (`HeldCache`); where that hold cannot be
    /// made, it is not kept.
    pub(super) fn json_plain_members(
        &mut self,
        value: Value,
        key: (ShapeId, Value),
        w: &mut JsonWriter,
    ) -> Option<std::rc::Rc<[JsonMember]>> {
        let shape = key.0.index();
        if let Some(Some((prototype, held))) = w.plans.get(shape)
            && *prototype == key.1
            && let Some(plan) = held.with(|plan| plan.clone())
        {
            return plan;
        }
        let plan = self.json_member_plan(value, key.0, w);
        let held = HeldCache::hold(plan.clone(), |dependent| {
            self.hold_chain_to_end(key.1, dependent)
        });
        if let Some(held) = held {
            if w.plans.len() <= shape {
                w.plans.resize_with(shape + 1, || None);
            }
            w.plans[shape] = Some((key.1, held));
        }
        plan
    }

    /// The member plan of `value`, of the shape `shape`: its enumerable data members, each with
    /// its key text in `w.key_text`. `None` when it has accessors, a `toJSON` in its chain, or a
    /// key that is not plain.
    fn json_member_plan(
        &mut self,
        value: Value,
        shape: ShapeId,
        w: &mut JsonWriter,
    ) -> Option<std::rc::Rc<[JsonMember]>> {
        // `json_plain_plan` decided that `value` is not a boxed primitive.
        (!self.shape_may_have_accessors(shape) && self.json_chain_lacks_to_json(value, w.to_json))
            .then(|| self.shape_enumerable_slots(value))
            .flatten()
            .and_then(|slots| {
                slots
                    .iter()
                    .map(|&(atom, slot)| {
                        self.plain_named_key(atom).then(|| {
                            let start = w.key_text.len() as u32;
                            w.key_text.push(b',');
                            self.write_json_key(atom, &mut w.key_text);
                            w.key_text.push(b':');
                            JsonMember {
                                atom,
                                slot,
                                key: (start, w.key_text.len() as u32),
                            }
                        })
                    })
                    .collect::<Option<std::rc::Rc<[JsonMember]>>>()
            })
    }
}
