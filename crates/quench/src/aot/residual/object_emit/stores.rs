//! The stores into array literals and growing arrays, and the object word a call takes as its receiver.
use super::super::emit::{Emitter, Held};
use super::super::kinds::{self, RANK_INT32, RANK_NUMBER, RANK_OPTIONAL, Val};
use super::super::lower::Edge;
use super::super::ops;
use super::super::trails;
use super::super::union;
use super::place;
use quench_layers::engine::closed::{self, ClosedPlans};
use quench_layers::engine::closed_code::{self as code, ir};
use quench_runtime::bytecode::{RegisterWindow, WideInstruction};

impl Emitter<'_, '_> {
    /// The plan of an indexed store into an array literal (`heap::store_element` bounded its key into the
    /// literal): the element's place past the word the key's int32 indexes, the value widened where the
    /// elements hold binary64s and it is an int32.
    pub(super) fn element_store_plan(
        &mut self,
        at: usize,
        state: &[Val],
        instruction: WideInstruction,
    ) -> Result<ClosedPlans, String> {
        let (site, shared) = match kinds::register(state, instruction.register_b())? {
            Val::Array(function, pc) => ((function, pc), false),
            Val::Arrays(sites) => (
                union::union_site(&self.module.analysis.facts, &sites.get())?,
                true,
            ),
            other => return Err(format!("an element store into {other:?}")),
        };
        let grown = self.module.analysis.facts.grown(site).is_some();
        let element = self.stored_element(state, instruction, site, !grown && !shared);
        let grow = if grown {
            self.element_grow(at, state, instruction, (site, shared), &element)?
        } else {
            None
        };
        let kind = kinds::register(state, instruction.register_a())?;
        let widen = element_store_widen(&kind, &element)?;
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

    /// The kind a store into the array at `site` writes in: a fixed literal's (`fixed`) element at an index the build
    /// fixes is held in that element's own form, as its reads and the literal's construction hold it
    /// (`fixed_or_masked_plan`, `constant_array`); any other store's in the form of the join of every element.
    fn stored_element(
        &self,
        state: &[Val],
        instruction: WideInstruction,
        site: (u32, u32),
        fixed: bool,
    ) -> Val {
        let facts = &self.module.analysis.facts;
        fixed
            .then(|| ops::fixed_index(&self.context(), state, instruction.operand_c(), site))
            .flatten()
            .and_then(|index| facts.element(site, index).cloned())
            .unwrap_or_else(|| facts.values(site))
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
        if self.key_bounded(at, state, instruction, (site, shared)) {
            return Ok(None);
        }
        let array = self.store_array(state, instruction.register_b())?;
        let key_kind = kinds::register(state, instruction.register_c())?;
        let key = self.grow_key(instruction, &key_kind)?;
        self.check_key(key, &key_kind);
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

    /// The 64-bit key a growing array's store writes at: an int32 sign-extended, an `Integer` (a binary64 integer)
    /// converted, saturated past `i64`. Any other Number is checked to be an int32, since one that is not names a property.
    fn grow_key(
        &mut self,
        instruction: WideInstruction,
        key_kind: &Val,
    ) -> Result<ir::Value, String> {
        Ok(
            match (
                self.read(usize::from(instruction.register_c()), key_kind),
                key_kind,
            ) {
                (Held::Number(key, RANK_INT32), _) => code::sign_extended(self.b, key),
                (Held::Number(key, RANK_NUMBER), Val::Integer(_)) => code::integer_key(self.b, key),
                (Held::Number(key, RANK_NUMBER), _) => {
                    let int32 = self.int32_or_restart(key);
                    code::sign_extended(self.b, int32)
                }
                _ => return Err("an element store at no int32 or Integer key".into()),
            },
        )
    }

    /// Whether a growing store's key needs no growth: a guard, or a comparison bounded it below the length
    /// (`trails::in_bounds`, which a shared array's register does not hold).
    fn key_bounded(
        &mut self,
        at: usize,
        state: &[Val],
        instruction: WideInstruction,
        (site, shared): ((u32, u32), bool),
    ) -> bool {
        let array = kinds::Bound {
            site,
            holder: ops::holder(&self.context(), at, instruction.register_b()),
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

    /// The array word a store into a growing array writes at register `register`.
    fn store_array(&mut self, state: &[Val], register: u16) -> Result<ir::Value, String> {
        let kind = kinds::register(state, register)?;
        let Held::Pointer(array) = self.read(usize::from(register), &kind) else {
            return Err("an element store into no array".into());
        };
        Ok(array)
    }

    /// Checks a key below 0 at run time, where `heap::store_element` did not bound it: a negative one names a property.
    fn check_key(&mut self, key: ir::Value, key_kind: &Val) {
        if key_kind.integer().is_none_or(|range| range.min < 0) {
            let zero = code::constant(self.b, ir::types::I64, 0);
            self.restart_unless(|b, held, restart| code::branch_below(b, key, zero, restart, held));
        }
    }

    /// A call of a known closure, the receiver register `receiver` its `this`: an object's address
    /// where the callee reads an object `this`.
    pub(in crate::aot::residual) fn call_method(
        &mut self,
        state: &[Val],
        function: u32,
        environment: Option<ir::Value>,
        receiver: u16,
        window: RegisterWindow,
    ) -> Result<Held, String> {
        let this = self.receiver_word(state, receiver);
        self.call_function(state, function, environment, this, window)
    }

    /// The object word register `receiver` holds as a call's `this`; `None` where its kind is no object.
    pub(in crate::aot::residual) fn receiver_word(
        &mut self,
        state: &[Val],
        receiver: u16,
    ) -> Option<ir::Value> {
        match kinds::register(state, receiver) {
            Ok(kind) if kind.is_pointer() => match self.read(usize::from(receiver), &kind) {
                Held::Pointer(value) => Some(value),
                _ => None,
            },
            _ => None,
        }
    }
}

/// Whether a store of a value of kind `kind` into an array of `element` widens it to the element's word: an int32
/// does (`closed::widened`), an int32-or-absent is its Number in a binary64 element (`Rep::Optional`).
fn element_store_widen(kind: &Val, element: &Val) -> Result<bool, String> {
    Ok(match (kind.held_rank(), element.held_rank()) {
        (Some(from), Some(to)) if from == to => false,
        (Some(RANK_INT32), Some(_)) => true,
        (Some(RANK_OPTIONAL), Some(RANK_NUMBER)) => false,
        (None, None) if kind.is_pointer() && element.is_pointer() => false,
        // A string in another form is its string value, a value of another kind a dynamic word
        // (`Emitter::converted_element`).
        (None, None) if kind.string() && element.string_value() => false,
        _ if matches!(element, Val::Dynamic(..)) => false,
        _ => {
            return Err(format!(
                "an element store of {kind:?} in an array of {element:?}"
            ));
        }
    })
}
