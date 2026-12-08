//! The stepped accesses of a fast loop copy (`loop_copy`). A covered access whose key advances by one per iteration is
//! addressed from the loop's pivot (`pivot`, the counter where it counts up): its address is the array's elements advanced
//! by the key's entry offset, computed once where the guard runs (`emit_steps`), plus the pivot's int32 scaled to the
//! element size. A register such accesses step
//! through reads its value the same way (`step_reads`), so the fast copy never advances it: its increments define values
//! no read takes, and the optimizer drops them. The guard runs before the fast copy, so these values dominate it.
use super::emit::{Emitter, Held};
use super::kinds::{Val, RANK_INT32};
use super::loop_access::Access;
use super::loop_counter::UP;
use super::loop_forms::{self, Form, Forms};
use super::loop_version::Version;
use super::lower::Key;
use super::object_emit::place;
use super::register_emit;
use quench_layers::engine::closed::{ClosedPlans, ElementAt, StepAt};
use quench_layers::engine::closed_code::{self as code, ir};
use quench_runtime::staged::sealed::FIELD_BYTES;

/// The stepped addresses of one fast loop copy, built where its guard runs (`emit_steps`).
#[derive(Clone, Debug, Default)]
pub(super) struct Steps {
    /// The loop counter's register.
    pub(super) counter: u16,
    /// Each register a stepped access advances, with `rel`: its entry value less the counter's entry value (int64).
    pub(super) bases: Vec<(u16, ir::Value)>,
    /// Each stepped access's pc and step: the array's elements at the key's offset from the counter (`elements + 8 *
    /// (rel + delta - counter delta + counter)`), an int64, whether the counter there is non-negative (`covers_counter`);
    /// for a key of the counter itself, the elements at its own key.
    pub(super) addresses: Vec<(usize, StepAt)>,
}

/// A register the fast copy reads at its stepped value: the counter's int32, plus `rel`, plus `adjust`.
#[derive(Clone, Copy, Debug)]
pub(super) struct StepRead {
    pub(super) slot: u16,
    pub(super) counter: u16,
    pub(super) rel: ir::Value,
    pub(super) adjust: i64,
}

/// Whether `access` is one the fast copy steps from the pivot: its key advances by one per iteration, as the pivot does.
/// The pivot's own keys are stepped too, at their own key: their elements are then a value of the fast copy alone, not
/// the array's elements word, which the slow copy redefines past each call that may grow it, so the allocator does not
/// merge the two copies' values into one range that a call crosses and spill it in both.
fn stepped(access: &Access) -> bool {
    access.stride == UP
}

/// Whether the counter `counter`, at its delta `cd` from its head value, is non-negative over every iteration: a guard of
/// `version` covers its keys stepping up from a delta at most `cd`, so its value there is at least a covered key.
fn covers_counter(version: &Version, counter: u16, cd: i64) -> bool {
    version
        .guards
        .iter()
        .any(|guard| guard.base == counter && guard.stride == UP && guard.low <= cd)
}

/// The form of the registers before `pc` of the span of `version`.
fn forms_at(version: &Version, pc: usize) -> Option<&Forms> {
    version.forms.get(pc.checked_sub(version.head)?)?.as_ref()
}

/// The counter's delta at `pc`: its value there is the counter's head value plus the delta.
fn counter_delta(version: &Version, pc: usize, counter: u16) -> Option<i64> {
    match loop_forms::form_of(forms_at(version, pc)?, counter)? {
        Form { head, delta } if head == counter => Some(delta),
        _ => None,
    }
}

impl Emitter<'_, '_> {
    /// Emits the stepped bases and addresses of the copy `copy`, in its guard block (its head's captured loads run first).
    pub(super) fn emit_steps(&mut self, copy: usize) -> Result<(), String> {
        let version = self.copies[copy].version.clone();
        let Some(counter) = self.pivot(&version) else {
            return Ok(());
        };
        let entry = self.state(version.head)?;
        let counter_entry = self.counter_entry(counter, &entry)?;
        let mut steps = Steps {
            counter,
            ..Steps::default()
        };
        for access in version
            .accesses
            .iter()
            .filter(|access| stepped(access))
        {
            let Some(cd) = counter_delta(&version, access.pc, counter) else {
                continue;
            };
            if !self.steppable(&version, access.base) {
                continue;
            }
            let step = match access.base == counter {
                true => self.own_step(&version, access, &entry),
                false => self.counter_step(&mut steps, (&version, access, cd), counter_entry, &entry),
            };
            if let Some(step) = step {
                steps.addresses.push((access.pc, step));
            }
        }
        self.copies[copy].steps = Some(steps);
        Ok(())
    }

    /// The step of `access`, a key of the counter itself: the array's elements, at the access's own key.
    fn own_step(&mut self, version: &Version, access: &Access, entry: &[Val]) -> Option<StepAt> {
        Some(StepAt {
            address: self.elements_at_entry(access.array, entry)?,
            index: None,
            non_negative: covers_counter(version, access.base, access.delta),
        })
    }

    /// The step of `access`, whose key the counter's delta `cd` there offsets: the array's elements at the key's entry
    /// offset from the counter, which indexes it.
    fn counter_step(
        &mut self,
        steps: &mut Steps,
        (version, access, cd): (&Version, &Access, i64),
        counter_entry: ir::Value,
        entry: &[Val],
    ) -> Option<StepAt> {
        let rel = self.base_rel(steps, access.base, counter_entry, entry)?;
        let elements = self.elements_at_entry(access.array, entry)?;
        let offset = code::offset(self.b, rel, access.delta - cd);
        let scaled = code::scaled(self.b, offset, FIELD_BYTES as i64);
        Some(StepAt {
            address: code::sum(self.b, elements, scaled),
            index: Some(steps.counter),
            non_negative: covers_counter(version, steps.counter, cd),
        })
    }

    /// The register the stepped keys of `version` advance with, one per iteration: its counter where that counts up, else
    /// the base of its first covered key that steps up and keeps its own form over the span (`steppable`), so that key keeps
    /// its register and the others read theirs as its offsets (`am3`'s `j` from `i`, while `n` counts down).
    fn pivot(&self, version: &Version) -> Option<u16> {
        if version.counter.step == UP {
            return Some(version.counter.register);
        }
        version
            .accesses
            .iter()
            .filter(|access| access.stride == UP)
            .map(|access| access.base)
            .find(|&base| self.steppable(version, base))
    }

    /// Whether the register `slot` steps over the span of `version`: an int at every reachable pc of the span and at each
    /// exit of it, and a form of its own head before and after each of them. So the fast copy never writes it (its writes
    /// are its forms, `register_emit::write_slot`), and each exit defines it from the counter (`exit_steps`).
    fn steppable(&self, version: &Version, slot: u16) -> bool {
        let span = version.head..=version.latch;
        let int_at = |pc: usize| {
            self.kinds
                .states
                .slot(pc, usize::from(slot))
                .is_some_and(|kind| matches!(kind, Val::Int(_)))
        };
        let own_form = |forms: Option<&Forms>| matches!(forms.and_then(|forms| loop_forms::form_of(forms, slot)), Some(Form { head, .. }) if head == slot);
        span.clone().all(|pc| {
            if !self.kinds.states.reached(pc) {
                return true;
            }
            let before = forms_at(version, pc);
            let after = before.map(|forms| self.transfer_at(pc, forms));
            int_at(pc) && own_form(before) && own_form(after.as_ref())
        }) && span.clone().all(|pc| {
            self.exit_targets(pc)
                .into_iter()
                .all(|to| span.contains(&to) || !self.kinds.states.reached(to) || int_at(to))
        })
    }

    /// The forms after the instruction at `pc`, from its forms before.
    fn transfer_at(&self, pc: usize, before: &Forms) -> Forms {
        let cx = self.context();
        loop_forms::transfer(&cx, pc, self.code[pc].split_return().0, before)
    }

    /// The pcs the instruction at `pc` may leave to: its successors and its handler.
    fn exit_targets(&self, pc: usize) -> Vec<usize> {
        let mut targets = loop_forms::successors(pc, self.code[pc].split_return().0);
        targets.extend(self.handler(pc).map(|handler| handler.target as usize));
        targets
    }

    /// Defines the stepped registers of the fast copy at its exit from `from` to `to`, where `enter` jumps: the copy never
    /// wrote them, so each takes its value from the counter and the form it holds after the instruction at `from`.
    pub(super) fn exit_steps(&mut self, from: Option<usize>, to: usize) -> Result<(), String> {
        let (Some(from), Some(active)) = (from, self.active) else {
            return Ok(());
        };
        let copy = &self.copies[active];
        let span = copy.version.head..=copy.version.latch;
        let (Some(steps), true) = (
            copy.steps.clone(),
            span.contains(&from) && !span.contains(&to),
        ) else {
            return Ok(());
        };
        if steps.bases.is_empty() {
            return Ok(());
        }
        let before = forms_at(&copy.version, from)
            .ok_or("an exit of no form")?
            .clone();
        let after = self.transfer_at(from, &before);
        let cd = match loop_forms::form_of(&after, steps.counter) {
            Some(Form { head, delta }) if head == steps.counter => delta,
            _ => return Err("an exit of no counter form".into()),
        };
        self.define_stepped(&steps, &after, cd)
    }

    /// Defines each stepped register from the counter, at its delta in `after` less the counter's `cd`.
    fn define_stepped(&mut self, steps: &Steps, after: &Forms, cd: i64) -> Result<(), String> {
        for &(slot, rel) in &steps.bases {
            let Some(Form { head, delta }) = loop_forms::form_of(after, slot) else {
                return Err("an exit of no stepped form".into());
            };
            if head != slot {
                return Err("an exit of no stepped form of its own".into());
            }
            let value = register_emit::counter_offset(
                self.b,
                &mut self.vars,
                steps.counter,
                rel,
                delta - cd,
            );
            let var = self
                .vars
                .get(self.b, Key::Numeric(usize::from(slot), RANK_INT32));
            self.b.def_var(var, value);
        }
        Ok(())
    }

    /// The counter's entry value, an int64.
    fn counter_entry(&mut self, counter: u16, entry: &[Val]) -> Result<ir::Value, String> {
        let kind = entry
            .get(usize::from(counter))
            .ok_or("a loop counter past the frame")?;
        match self.read(usize::from(counter), kind) {
            Held::Number(value, RANK_INT32) => Ok(code::sign_extended(self.b, value)),
            _ => Err(format!("a loop counter of {kind:?} at its entry")),
        }
    }

    /// The entry value of `base` less the counter's, a value the guard block defines once for every stepped access that
    /// advances `base` (`steps.bases`). `None` where `base` holds no int32 at the entry.
    fn base_rel(
        &mut self,
        steps: &mut Steps,
        base: u16,
        counter_entry: ir::Value,
        entry: &[Val],
    ) -> Option<ir::Value> {
        if let Some((_, rel)) = steps.bases.iter().find(|(slot, _)| *slot == base) {
            return Some(*rel);
        }
        let kind = entry.get(usize::from(base))?;
        let Held::Number(value, RANK_INT32) = self.read(usize::from(base), kind) else {
            return None;
        };
        let value = code::sign_extended(self.b, value);
        let rel = code::difference(self.b, value, counter_entry);
        steps.bases.push((base, rel));
        Some(rel)
    }

    /// The elements of the array in `slot` at the entry: a literal's words, or a growing array's (or union's) values
    /// through its header (the array is unchanged over the loop, `loop_access::access`, and a covered union is growing).
    fn elements_at_entry(&mut self, slot: u16, entry: &[Val]) -> Option<ir::Value> {
        let kind = entry.get(usize::from(slot))?;
        let literal = match kind {
            Val::Array(function, pc) => {
                self.module.analysis.facts.grown((*function, *pc)).is_none()
            }
            _ => false,
        };
        if literal {
            return match self.read(usize::from(slot), kind) {
                Held::Pointer(words) => Some(words),
                _ => None,
            };
        }
        kind.is_array()
            .then(|| self.grown_values(usize::from(slot)))
    }

    /// Whether `++` of `register` before `pc` in the fast copy being emitted steps a covered key: its form there is a
    /// guard's base plus a delta the guard covers, so it holds a key below an array's length, an int32 word, and the step stays int32.
    pub(super) fn steps_covered_key(&self, pc: usize, register: u16) -> bool {
        let Some(version) = self.active.map(|active| &self.copies[active].version) else {
            return false;
        };
        let form = forms_at(version, pc).and_then(|forms| loop_forms::form_of(forms, register));
        let Some(Form { head, delta }) = form else {
            return false;
        };
        version.guards.iter().any(|guard| {
            guard.base == head && guard.stride == UP && (guard.low..=guard.high).contains(&delta)
        })
    }

    /// The registers the fast copy reads at their stepped values before the instruction at `pc`.
    pub(super) fn step_reads(&self, pc: usize) -> Vec<StepRead> {
        let Some(copy) = self.active.map(|active| &self.copies[active]) else {
            return Vec::new();
        };
        let Some(steps) = copy.steps.as_ref() else {
            return Vec::new();
        };
        let Some(cd) = counter_delta(&copy.version, pc, steps.counter) else {
            return Vec::new();
        };
        let Some(forms) = forms_at(&copy.version, pc) else {
            return Vec::new();
        };
        steps
            .bases
            .iter()
            .filter_map(|&(slot, rel)| match loop_forms::form_of(forms, slot)? {
                Form { head, delta } if head == slot => Some(StepRead {
                    slot,
                    counter: steps.counter,
                    rel,
                    adjust: delta - cd,
                }),
                _ => None,
            })
            .collect()
    }

    /// The stepped address of the access at `pc` in the fast copy being emitted, if it has one.
    pub(super) fn step_at(&self, pc: usize) -> Option<StepAt> {
        let steps = self.copies[self.active?].steps.as_ref()?;
        steps.addresses.iter().find(|(at, _)| *at == pc).map(|&(_, step)| step)
    }

    /// The plan of an element read at `at` of an array literal of `site`, when the fast copy steps it.
    pub(super) fn stepped_plan(
        &self,
        at: usize,
        site: (u32, u32),
    ) -> Result<Option<ClosedPlans>, String> {
        let Some(step) = self.step_at(at) else {
            return Ok(None);
        };
        let element = place(0, &self.module.analysis.facts.values(site))?;
        Ok(Some(ClosedPlans {
            element_read: Some(ElementAt::Stepped { step, element }),
            ..ClosedPlans::default()
        }))
    }
}
