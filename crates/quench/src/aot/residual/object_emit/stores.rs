//! Indexed stores into array literals and growing arrays in a residual function (`object_emit`): the element's
//! place, the widening its kind takes, and the growth a store past the length needs.
use super::*;

impl Emitter<'_, '_> {
    /// The plan of an indexed store into an array literal (`heap::store_element` bounded its key into the
    /// literal): the element's place past the word the key's int32 indexes, the value widened where the
    /// elements hold binary64s and it is an int32.
    pub(in crate::aot::residual) fn element_store_plan(
        &mut self,
        at: usize,
        state: &[Val],
        instruction: WideInstruction,
    ) -> Result<ClosedPlans, String> {
        let (site, shared) = match kinds::register(state, instruction.register_b())? {
            Val::Array(function, pc) => ((function, pc), false),
            Val::Arrays(sites) => (
                super::super::union::union_site(&self.module.analysis.facts, &sites.get())?,
                true,
            ),
            _ => return Err("an element store into no array literal".into()),
        };
        let element = self.module.analysis.facts.values(site);
        let grown = self.module.analysis.facts.grown(site).is_some();
        let grow = if grown {
            self.element_grow(at, state, instruction, (site, shared), &element)?
        } else {
            None
        };
        let kind = kinds::register(state, instruction.register_a())?;
        let widen = self.element_store_widen(&kind, &element)?;
        Ok(ClosedPlans {
            element_store: Some(closed::ElementStore {
                place: place(0, &element)?,
                widen,
                through: grown.then_some(instruction.register_b()),
                grow,
                step: self.step_at(at),
            }),
            ..ClosedPlans::default()
        })
    }

    /// Whether a store of a value of kind `kind` into an array of `element` widens it to the element's word: an int32
    /// does (`closed::widened`), an int32-or-absent is its Number in a binary64 element (`Rep::Optional`).
    fn element_store_widen(&self, kind: &Val, element: &Val) -> Result<bool, String> {
        Ok(match (kind.held_rank(), element.held_rank()) {
            (Some(from), Some(to)) if from == to => false,
            (Some(RANK_INT32), Some(_)) => true,
            (Some(RANK_OPTIONAL), Some(RANK_NUMBER)) => false,
            (None, None) if kind.is_pointer() && element.is_pointer() => false,
            _ => {
                return Err(format!(
                    "an element store of {kind:?} in an array of {element:?}"
                ));
            }
        })
    }

    /// The growth a store into a growing array (`site`, `shared` where its register holds several arrays) needs, where
    /// no comparison bounded its key below the length: the growth edge and the operands it takes, which the store
    /// checks at the write (`ElementGrow`), after its value is computed. `None` where a comparison bounded the key.
    fn element_grow(
        &mut self,
        at: usize,
        state: &[Val],
        instruction: WideInstruction,
        (site, shared): ((u32, u32), bool),
        element: &Val,
    ) -> Result<Option<closed::ElementGrow>, String> {
        if self.store_in_bounds(at, state, instruction, (site, shared)) {
            return Ok(None);
        }
        let array = kinds::register(state, instruction.register_b())?;
        let Held::Pointer(array) = self.read(usize::from(instruction.register_b()), &array) else {
            return Err("an element store into no array".into());
        };
        let key = self.grow_key(state, instruction)?;
        let absent = self.hole_word(element)?;
        let length = self.grown_length(usize::from(instruction.register_b()));
        self.note_call();
        Ok(Some(closed::ElementGrow {
            edge: self.edge_callee(Edge::ArrayReserve),
            register: instruction.register_b(),
            array,
            length,
            key,
            absent,
        }))
    }

    /// Whether a store into a growing array needs no growth: the point is guarded, or a relation of the point bounds its
    /// key below the length (`trails::in_bounds`), where the register holds one array.
    fn store_in_bounds(
        &self,
        at: usize,
        state: &[Val],
        instruction: WideInstruction,
        (site, shared): ((u32, u32), bool),
    ) -> bool {
        let array = kinds::Bound {
            site,
            holder: super::super::ops::holder(&self.context(), at, instruction.register_b()),
        };
        self.guarded(at)
            || (!shared
                && trails::in_bounds(
                    state,
                    &self.kinds.relations[at],
                    instruction.register_c(),
                    array,
                ))
    }

    /// The 64-bit key a growing store writes at: an int32 sign-extended, an `Integer` (a binary64 integer) converted,
    /// saturated past `i64`.
    fn grow_key(
        &mut self,
        state: &[Val],
        instruction: WideInstruction,
    ) -> Result<ir::Value, String> {
        let key = kinds::register(state, instruction.register_c())?;
        Ok(
            match (self.read(usize::from(instruction.register_c()), &key), &key) {
                (Held::Number(key, RANK_INT32), _) => code::sign_extended(self.b, key),
                (Held::Number(key, super::super::kinds::RANK_NUMBER), Val::Integer(_)) => {
                    code::integer_key(self.b, key)
                }
                _ => return Err("an element store at no int32 or Integer key".into()),
            },
        )
    }
}
