//! The plans of the element reads of array literals, growing arrays and `process.argv`: at a key the build fixes, a key a
//! comparison bounded, or a key tested against the length, with the hole a read past the literal takes.
use super::super::emit::{Emitter, Held};
use super::super::heap;
use super::super::kinds::{self, Val};
use super::super::ops;
use super::super::register_emit;
use super::super::trails;
use super::super::union;
use super::{place, register_of};
use quench_layers::engine::closed::{ClosedPlans, ElementAt, Rep};
use quench_layers::engine::closed_code::{self as code, ir};
use quench_runtime::bitset::BitSet;
use quench_runtime::bytecode::WideInstruction;
use quench_runtime::staged::sealed;

impl Emitter<'_, '_> {
    /// The plan of an element read or store of an array literal: `element_store_plan` for a store, else the read's
    /// plan, which an argument of `process.argv` or a union of arrays takes its own way.
    pub(in crate::aot::residual) fn element_plan(
        &mut self,
        at: usize,
        state: &[Val],
        instruction: WideInstruction,
    ) -> Result<ClosedPlans, String> {
        if instruction.op().stores_element() {
            return self.element_store_plan(at, state, instruction);
        }
        if let Some(plan) = self.whole_read_plan(at, state, instruction)? {
            return Ok(plan);
        }
        let (site, shared) = match kinds::operand(&self.context(), state, instruction.operand_b()) {
            Ok(Val::Array(function, pc)) => ((function, pc), false),
            Ok(Val::Arrays(sites)) => (
                union::union_site(&self.module.analysis.facts, &sites.get())?,
                true,
            ),
            _ => return self.argument_plan(at, state, instruction),
        };
        if shared && !self.guarded(at) {
            return self.union_element_plan(at, state, instruction, site);
        }
        self.literal_element_plan(at, state, instruction, site)
    }

    /// The plan of a read whose value the build holds whole (a text every element it reaches is): it loads nothing.
    fn whole_read_plan(
        &mut self,
        at: usize,
        state: &[Val],
        instruction: WideInstruction,
    ) -> Result<Option<ClosedPlans>, String> {
        let read = self
            .after(at)?
            .get(usize::from(instruction.result_register()))
            .cloned()
            .ok_or("a read past the frame")?;
        if read.whole()
            && matches!(
                kinds::operand(&self.context(), state, instruction.operand_b()),
                Ok(Val::Array(..))
            )
        {
            let placeholder = code::constant(self.b, self.module.pointer, 0);
            return Ok(Some(ClosedPlans {
                element_read: Some(ElementAt::Known(placeholder, Rep::Static)),
                ..ClosedPlans::default()
            }));
        }
        Ok(None)
    }

    /// The plan of an indexed read of a union of arrays at a key that is not guarded: the key's kind decides it, and an
    /// unbounded key is tested per element (`unbounded_element_plan`).
    fn union_element_plan(
        &mut self,
        at: usize,
        state: &[Val],
        instruction: WideInstruction,
        site: (u32, u32),
    ) -> Result<ClosedPlans, String> {
        let key = kinds::index_kind(kinds::operand(
            &self.context(),
            state,
            instruction.operand_c(),
        )?);
        match key {
            Val::Int(_)
            | Val::Number
            | Val::Real(..)
            | Val::Integer(_)
            | Val::NumberOptional(_) => self.unbounded_element_plan(at, instruction, site, &key),
            other => Err(format!("an element of a union of arrays at {other:?}")),
        }
    }

    /// The plan of an indexed read of the array literal (or growing array) at `site`: its key's bounds decide between
    /// the element the key names, an optional read, a tested read, and the masked or fixed element.
    fn literal_element_plan(
        &mut self,
        at: usize,
        state: &[Val],
        instruction: WideInstruction,
        site: (u32, u32),
    ) -> Result<ClosedPlans, String> {
        let bounded = self.key_in_bounds(at, state, instruction, site);
        if let Some(plan) = self.keyed_element_plan(at, state, instruction, site, bounded)? {
            return Ok(plan);
        }
        // A covered access the fast copy steps reads at its stepped address (`loop_step`).
        if let Some(plan) = self.stepped_plan(at, site)? {
            return Ok(plan);
        }
        // A fixed literal's element at an index the build fixes stays in its variable, guarded or not.
        if self.module.analysis.facts.grown(site).is_none() {
            if let Some(at) = self.held_element(state, instruction, site)? {
                return Ok(ClosedPlans {
                    element_read: Some(at),
                    ..ClosedPlans::default()
                });
            }
        }
        if bounded {
            return self.bounded_element_plan(at, instruction, site);
        }
        self.fixed_or_masked_plan(at, state, instruction, site)
    }

    /// Whether the read is guarded, or its key is bounded below the literal's length at this point (`trails::in_bounds`).
    fn key_in_bounds(
        &mut self,
        at: usize,
        state: &[Val],
        instruction: WideInstruction,
        site: (u32, u32),
    ) -> bool {
        self.guarded(at)
            || instruction.operand_c().register_index().is_some_and(|key| {
                let Some(holder) = ops::element_holder(&self.context(), at, instruction) else {
                    return false;
                };
                trails::in_bounds(
                    state,
                    &self.kinds.relations[at],
                    key,
                    kinds::Bound { site, holder },
                )
            })
    }

    /// The plan of a read at a key the build types as an optional, a number, or an int32 no comparison bounded in a
    /// growing array: `None` where the key's kind takes no plan of its own.
    fn keyed_element_plan(
        &mut self,
        at: usize,
        state: &[Val],
        instruction: WideInstruction,
        site: (u32, u32),
        bounded: bool,
    ) -> Result<Option<ClosedPlans>, String> {
        let key =
            kinds::operand(&self.context(), state, instruction.operand_c()).map(kinds::index_kind);
        match key {
            // A key that is an int32 in the literal's bounds or absent reads its element or `undefined` (`Val::Optional`).
            Ok(key @ Val::Optional(range, _)) => self
                .optional_element_plan(at, instruction, site, (&key, range))
                .map(Some),
            // A Number key, or a growing array's int32 key no comparison bounded, is tested (`ops::element`).
            Ok(key @ (Val::Number | Val::Real(..) | Val::Integer(_))) => self
                .unbounded_element_plan(at, instruction, site, &key)
                .map(Some),
            Ok(key @ Val::Int(_))
                if !bounded && self.module.analysis.facts.grown(site).is_some() =>
            {
                self.unbounded_element_plan(at, instruction, site, &key)
                    .map(Some)
            }
            _ => Ok(None),
        }
    }

    /// The plan of an index a comparison bounded below the array's length: one of its values, with no test: a fixed
    /// literal's words, or a growing array's values through its record.
    fn bounded_element_plan(
        &mut self,
        at: usize,
        instruction: WideInstruction,
        site: (u32, u32),
    ) -> Result<ClosedPlans, String> {
        let element = place(0, &self.module.analysis.facts.values(site))?;
        let at = match self.module.analysis.facts.grown(site) {
            Some(_) => {
                let array = register_of(instruction.operand_b(), "an array of no register")?;
                let values = self.grown_values(array);
                self.indexed_at(at, instruction, element, Some(values))
            }
            None => self.indexed_at(at, instruction, element, None),
        };
        Ok(ClosedPlans {
            element_read: Some(at),
            ..ClosedPlans::default()
        })
    }

    /// The element `at` of the read's own key, through the literal's values where a growing array's record holds them.
    fn indexed_at(
        &self,
        at: usize,
        instruction: WideInstruction,
        element: sealed::Place,
        through: Option<ir::Value>,
    ) -> ElementAt {
        let Some((key, constant)) = instruction
            .operand_c()
            .register_index()
            .and_then(|key| self.offset_key(at, key))
        else {
            return Self::at_key(element, through);
        };
        let words = i32::try_from(heap::FIELD_BYTES).unwrap_or(i32::MAX);
        match constant
            .checked_mul(words)
            .and_then(|bytes| element.offset.checked_add(bytes))
        {
            Some(offset) => ElementAt::Offset {
                element: sealed::Place { offset, ..element },
                key,
                through,
            },
            None => Self::at_key(element, through),
        }
    }

    /// The element at the read's own key: of a growing array's values (`through`), else of the literal's words.
    fn at_key(element: sealed::Place, through: Option<ir::Value>) -> ElementAt {
        match through {
            Some(values) => ElementAt::Through { values, element },
            None => ElementAt::Indexed(element),
        }
    }

    /// The variable the element an indexed read of the literal at `site` names stays in (`element_key`), where the
    /// build fixes the index (`ops::fixed_index`); `None` where it does not, or the element has no variable.
    fn held_element(
        &mut self,
        state: &[Val],
        instruction: WideInstruction,
        site: (u32, u32),
    ) -> Result<Option<ElementAt>, String> {
        let Some(index) = ops::fixed_index(&self.context(), state, instruction.operand_c(), site)
        else {
            return Ok(None);
        };
        let Ok((_, element)) = self.element_at(site, index) else {
            return Ok(None);
        };
        let Some(key) = self.element_key(site, index, &element) else {
            return Ok(None);
        };
        let var = self.vars.get(self.b, key);
        let rep = register_emit::rep_of(match element.held_rank() {
            Some(rank) => Held::Number(self.b.use_var(var), rank),
            None => Held::Pointer(self.b.use_var(var)),
        });
        Ok(Some(ElementAt::Known(
            rep.0.ok_or("an element of no word")?,
            rep.1,
        )))
    }

    /// Whether no path from the instruction at `pc` comes back to it.
    pub(super) fn built_once(&self, pc: usize) -> bool {
        let code = self.module.analysis.bodies.code(self.index);
        let (mut seen, mut work) = (BitSet::new(code.len()), vec![pc]);
        while let Some(at) = work.pop() {
            let mut next = Vec::new();
            quench_runtime::bytecode::for_each_instruction_successor(at, code[at], |to| {
                next.push(to)
            });
            for to in next.into_iter().filter(|to| *to < code.len()) {
                if to == pc {
                    return false;
                }
                if seen.insert(to) {
                    work.push(to);
                }
            }
        }
        true
    }

    /// The plan of a read at a key no comparison bounds: at an index the build fixes, its element's variable or sealed
    /// word; at a key masked into the literal, the union of the elements it reaches; else a tested read
    /// (`unbounded_element_plan`).
    fn fixed_or_masked_plan(
        &mut self,
        at: usize,
        state: &[Val],
        instruction: WideInstruction,
        site: (u32, u32),
    ) -> Result<ClosedPlans, String> {
        let Some(index) = ops::fixed_index(&self.context(), state, instruction.operand_c(), site)
        else {
            return self.masked_plan(at, state, instruction, site);
        };
        let at = match self.held_element(state, instruction, site)? {
            Some(at) => at,
            None => {
                let (offset, element) = self.element_at(site, index)?;
                ElementAt::Sealed(place(offset, &element)?)
            }
        };
        Ok(ClosedPlans {
            element_read: Some(at),
            ..ClosedPlans::default()
        })
    }

    /// The plan of an element read at a key whose range is masked into the literal: the union of the elements it
    /// reaches; any other key's is the unbounded read's (`unbounded_element_plan`).
    fn masked_plan(
        &mut self,
        at: usize,
        state: &[Val],
        instruction: WideInstruction,
        site: (u32, u32),
    ) -> Result<ClosedPlans, String> {
        let Ok(key @ Val::Int(range)) =
            kinds::operand(&self.context(), state, instruction.operand_c())
        else {
            return Ok(ClosedPlans::default());
        };
        if !ops::masked_within(&self.context(), site, range) {
            return self.unbounded_element_plan(at, instruction, site, &key);
        }
        let element = union::masked_element(&self.context(), site, ops::masked(range)?)?;
        Ok(ClosedPlans {
            element_read: Some(self.indexed_at(at, instruction, place(0, &element)?, None)),
            ..ClosedPlans::default()
        })
    }

    /// The plan of an element read of `process.argv`: the host reads the argument at the edge into the result's words
    /// (its bytes and length), and the row defines the Static value it is to the build.
    fn argument_plan(
        &mut self,
        pc: usize,
        state: &[Val],
        instruction: WideInstruction,
    ) -> Result<ClosedPlans, String> {
        let held = self.argument(state, instruction)?;
        let result = usize::from(instruction.result_register());
        let kind = self
            .after(pc)?
            .get(result)
            .cloned()
            .ok_or("an argument read past the frame")?;
        self.write(result, &kind, held);
        let placeholder = code::constant(self.b, self.module.pointer, 0);
        Ok(ClosedPlans {
            element_read: Some(ElementAt::Known(placeholder, Rep::Static)),
            ..ClosedPlans::default()
        })
    }
}
