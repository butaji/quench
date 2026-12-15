//! A function's environment clone plans (`CloneEnv`) as its compiler makes them.
use super::FunctionCompiler;
use crate::bitset::BitSet;
use crate::bytecode::{Op, Register};

#[derive(Default)]
pub(in crate::compile) struct ClonePlans {
    /// Each plan's fresh slots.
    pub(in crate::compile) slots: Vec<Vec<u16>>,
    /// For each plan, the lexical scopes active at its site, outermost first, as indices of
    /// `scope_slots`; see `per_site_environment_clones`.
    scopes: Vec<Vec<u32>>,
    /// The sorted local slots of a lexical scope's bindings, once per scope (`lexical_slots`).
    scope_slots: Vec<Box<[u16]>>,
    /// Plans that open a class evaluation, by plan index; their slots are never reset.
    pub(in crate::compile) class: BitSet,
    /// How many loop statements (heads and bodies) enclose the code being compiled: code
    /// inside may execute again in one activation.
    loop_depth: u32,
    /// The plans `clone_environment_slots` made, by the hash of their slots and scopes, so a
    /// block entered again with the same scopes reuses its plan without comparing every plan.
    lookup: hashbrown::HashTable<u32>,
    /// The next block scope entered is the body of a loop whose per-iteration clone plan
    /// this is (`iteration_body`): the body's slots join that plan rather than a clone of
    /// their own.
    fresh_iteration_body: Option<usize>,
    /// The slots the bodies of the enclosing per-iteration loops gave their loop's plans,
    /// innermost last, which the loop's next-iteration clone makes fresh too.
    iteration_body_slots: Vec<Vec<u16>>,
}

impl FunctionCompiler<'_, '_> {
    /// Runs `compile` for a loop statement.
    pub(in crate::compile) fn looping(&mut self, compile: impl FnOnce(&mut Self)) {
        self.records.clone_plans.loop_depth += 1;
        compile(self);
        self.records.clone_plans.loop_depth -= 1;
    }

    /// Only a class evaluated again in one activation (inside a loop) needs its own copy of
    /// the environment; copying it costs every slot of the scope per class.
    pub(in crate::compile) fn open_class_clone(&mut self) -> Option<usize> {
        (self.records.clone_plans.loop_depth > 0).then(|| {
            let scopes = self.active_lexical_slots();
            let plan = self.push_environment_clone(Vec::new(), scopes);
            self.records.clone_plans.class.insert_growing(plan);
            self.emit(
                Op::CloneEnv,
                Register::from_raw(0),
                Register::from_raw(0),
                Register::from_raw(0),
                plan as u32,
            );
            plan
        })
    }

    /// The class's own slots, allocated since `first_slot`, are what its clone makes fresh.
    pub(in crate::compile) fn fill_class_clone(&mut self, plan: Option<usize>, first_slot: usize) {
        if let Some(plan) = plan {
            self.records.clone_plans.slots[plan] = (first_slot..self.locals.len())
                .map(|slot| slot as u16)
                .collect();
        }
    }

    /// Compiles `body`, a loop body run once per per-iteration clone (plan `cloned`, made at
    /// the loop head) and returns the slots the body block gave that plan. The body block's
    /// entry clone would copy the environment the iteration clone has just copied, so its
    /// slots join the iteration plan as fresh slots instead: the block still initializes them
    /// on entry (`initialize_tdz_slots`), and a closure capturing them keeps the iteration
    /// clone observable (`remove_unobservable_clones` looks at fresh slots). That halves the
    /// copies of a `for (let i...) { let j...; escaping closure }` iteration. The caller
    /// passes the returned slots to `clone_iteration_environment` at a next-iteration site.
    pub(in crate::compile) fn iteration_body(
        &mut self,
        body: &oxc_ast::ast::Statement<'_>,
        cloned: Option<usize>,
    ) -> Vec<u16> {
        let joins = cloned.filter(|_| matches!(body, oxc_ast::ast::Statement::BlockStatement(_)));
        self.records.clone_plans.fresh_iteration_body = joins;
        self.records
            .clone_plans
            .iteration_body_slots
            .push(Vec::new());
        self.statement(body);
        self.records.clone_plans.fresh_iteration_body = None;
        self.records
            .clone_plans
            .iteration_body_slots
            .pop()
            .unwrap_or_default()
    }

    /// The plan of a clone of `slots`, emitted; `None` (and nothing emitted) for no slots.
    pub(in crate::compile) fn clone_environment_slots(&mut self, slots: Vec<u16>) -> Option<usize> {
        let index = self.plan_environment_clone(slots)?;
        self.emit(
            Op::CloneEnv,
            Register::from_raw(0),
            Register::from_raw(0),
            Register::from_raw(0),
            index as u32,
        );
        Some(index)
    }

    /// The next-iteration clone of a loop whose head scope has `slots` and whose body block
    /// gave `body` to the head plan (`iteration_body`).
    pub(in crate::compile) fn clone_iteration_environment(
        &mut self,
        mut slots: Vec<u16>,
        body: &[u16],
    ) {
        slots.extend_from_slice(body);
        self.clone_environment_slots(slots);
    }

    /// The block scope entry clone of `slots`, or, for a loop body block, the slots joined
    /// to the loop's iteration plan (`iteration_body`).
    pub(in crate::compile) fn clone_block_environment_slots(&mut self, slots: Vec<u16>) {
        match self.records.clone_plans.fresh_iteration_body.take() {
            Some(plan) => {
                let fresh = &mut self.records.clone_plans.slots[plan];
                fresh.extend_from_slice(&slots);
                fresh.sort_unstable();
                fresh.dedup();
                if let Some(body) = self.records.clone_plans.iteration_body_slots.last_mut() {
                    *body = slots;
                }
            }
            None => {
                self.clone_environment_slots(slots);
            }
        }
    }

    /// The plan for a clone of `slots` at the current site, made or found; `None` for no slots.
    fn plan_environment_clone(&mut self, mut slots: Vec<u16>) -> Option<usize> {
        slots.sort_unstable();
        slots.dedup();
        if slots.is_empty() {
            return None;
        }
        let scopes = self.active_lexical_slots();
        let hash = plan_hash(&slots, &scopes);
        let (clones, clone_scopes) = (
            &self.records.clone_plans.slots,
            &self.records.clone_plans.scopes,
        );
        let found = self.records.clone_plans.lookup.find(hash, |&index| {
            clones[index as usize] == slots && clone_scopes[index as usize] == scopes
        });
        let index = match found {
            Some(&index) => index as usize,
            None => {
                let index = self.push_environment_clone(slots, scopes);
                let (clones, clone_scopes) = (
                    &self.records.clone_plans.slots,
                    &self.records.clone_plans.scopes,
                );
                self.records
                    .clone_plans
                    .lookup
                    .insert_unique(hash, index as u32, |&index| {
                        plan_hash(&clones[index as usize], &clone_scopes[index as usize])
                    });
                index
            }
        };
        Some(index)
    }

    /// Adds a clone plan for `slots`, sited where the lexical scopes `scopes` are active,
    /// and returns its index.
    pub(in crate::compile) fn push_environment_clone(
        &mut self,
        slots: Vec<u16>,
        scopes: Vec<u32>,
    ) -> usize {
        self.records.clone_plans.slots.push(slots);
        self.records.clone_plans.scopes.push(scopes);
        self.records.clone_plans.slots.len() - 1
    }

    /// The lexical scopes active at the current position, outermost first (`lexical_slots`).
    pub(in crate::compile) fn active_lexical_slots(&mut self) -> Vec<u32> {
        (0..self.lexical.scopes.len())
            .map(|index| self.lexical_slots(index))
            .collect()
    }

    /// The sorted local slots of lexical scope `index`'s bindings.
    pub(in crate::compile) fn lexical_scope_slots_of(&mut self, index: usize) -> &[u16] {
        let id = self.lexical_slots(index);
        &self.records.clone_plans.scope_slots[id as usize]
    }

    /// The index in `ClonePlans::scope_slots` of lexical scope `index`'s slots: made once per
    /// scope and shared by every plan sited in it, until a target it found unslotted gains a
    /// slot.
    fn lexical_slots(&mut self, index: usize) -> u32 {
        if let Some((epoch, id)) = self.lexical.scopes[index].slots
            && epoch == self.capture_memo.unslotted_epoch
        {
            return id;
        }
        let mut slots = Vec::new();
        for at in self.lexical.scopes[index].bindings.clone() {
            let target = self.lexical_binding(at).target;
            match self.regs.local_slots.get(&target) {
                Some(slot) => slots.push(*slot),
                None => {
                    self.capture_memo
                        .unslotted_targets
                        .insert_growing(target as usize);
                }
            }
        }
        slots.sort_unstable();
        slots.dedup();
        let id = self.records.clone_plans.scope_slots.len() as u32;
        self.records.clone_plans.scope_slots.push(slots.into());
        self.lexical.scopes[index].slots = Some((self.capture_memo.unslotted_epoch, id));
        id
    }

    /// The clone plans the function runs. A clone owns its fresh slots; every
    /// other slot is shared with the slot's owner. A slot some clone owns but
    /// whose scope is not active at another clone's site (an inner loop's or
    /// a loop body's binding, seen from the loop's next iteration) is out of
    /// reach there, so that clone resets it: sharing or copying it would keep
    /// the previous iteration's environment, and through it every earlier
    /// one, alive for as long as the activation runs. A class's slots (its
    /// private names, homes and field initializers) are no lexical scope's
    /// bindings, yet remain reachable from nested classes and closures created
    /// while the class evaluates, so class clones' slots are never reset.
    /// The owned slots are stored once; each plan lists only the owned slots of
    /// the scopes active at its site, which it keeps.
    pub(in crate::compile) fn per_site_environment_clones(
        &mut self,
    ) -> crate::bytecode::EnvironmentClones {
        let plans = std::mem::take(&mut self.records.clone_plans);
        let mut owned = plans
            .slots
            .iter()
            .enumerate()
            .filter(|(plan, _)| !plans.class.contains(*plan))
            .flat_map(|(_, slots)| slots)
            .copied()
            .collect::<Vec<_>>();
        owned.sort_unstable();
        owned.dedup();
        let owned_in = owned_slots_of_scopes(&plans.scope_slots, &owned, self.locals.len());
        let plans = plans
            .slots
            .into_iter()
            .zip(plans.scopes)
            .map(|(fresh, active)| {
                let kept = kept_slots(&active, &fresh, &owned_in);
                crate::bytecode::EnvironmentClone { fresh, kept }
            })
            .collect::<Vec<_>>();
        crate::bytecode::EnvironmentClones::new(owned, plans)
    }
}

/// Of each lexical scope's slots, those in the sorted `owned`: once per scope, not per plan.
fn owned_slots_of_scopes(
    scope_slots: &[Box<[u16]>],
    owned: &[u16],
    slot_count: usize,
) -> Vec<Vec<u16>> {
    let mut is_owned = crate::bitset::BitSet::new(slot_count);
    owned.iter().for_each(|slot| {
        is_owned.insert(usize::from(*slot));
    });
    scope_slots
        .iter()
        .map(|slots| {
            slots
                .iter()
                .copied()
                .filter(|slot| is_owned.contains(usize::from(*slot)))
                .collect()
        })
        .collect()
}

/// The owned slots of the scopes `active` at a plan's site that it does not make `fresh`.
fn kept_slots(active: &[u32], fresh: &[u16], owned_in: &[Vec<u16>]) -> Vec<u16> {
    let mut kept: Vec<u16> = active
        .iter()
        .flat_map(|scope| &owned_in[*scope as usize])
        .copied()
        .filter(|slot| fresh.binary_search(slot).is_err())
        .collect();
    kept.sort_unstable();
    kept.dedup();
    kept
}

/// The hash of a clone plan's slots and scopes, the key of `ClonePlans::lookup`.
fn plan_hash(slots: &[u16], scopes: &[u32]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = rustc_hash::FxHasher::default();
    (slots, scopes).hash(&mut hasher);
    hasher.finish()
}
