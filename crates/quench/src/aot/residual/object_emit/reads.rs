//! Indexed reads of array literals: the element a read takes at the key its site fixes, or at a key a comparison
//! bounded, held in its variable where the build keeps it, else read from its sealed word.
use super::super::{
    lower::{Key, POINTER_ELEMENT},
    ops, register_emit, trails, union,
};
use super::*;
use quench_layers::engine::closed::{ElementAt, Rep};

impl Emitter<'_, '_> {
    /// The site an indexed read takes its element from, with `true` where its register holds several arrays
    /// (`union::union_site`); `None` where it holds no array literal, which is a `process.argv` read.
    pub(super) fn read_site(
        &self,
        state: &[Val],
        instruction: WideInstruction,
    ) -> Result<Option<((u32, u32), bool)>, String> {
        Ok(
            match kinds::operand(&self.context(), state, instruction.operand_b()) {
                Ok(Val::Array(function, pc)) => Some(((function, pc), false)),
                Ok(Val::Arrays(sites)) => Some((
                    union::union_site(&self.module.analysis.facts, &sites)?,
                    true,
                )),
                _ => None,
            },
        )
    }

    /// The plan of an indexed read of the literal or growing array at `site`: a union's elements at an unbounded key,
    /// else the read its key and the fixed index select.
    pub(super) fn site_read_plan(
        &mut self,
        at: usize,
        state: &[Val],
        instruction: WideInstruction,
        site: (u32, u32),
        shared: bool,
    ) -> Result<ClosedPlans, String> {
        if shared && !self.guarded(at) {
            return self.union_element_plan(at, state, instruction, site);
        }
        let bounded = self.bounded_read(at, state, instruction, site);
        if let Some(plan) = self.keyed_read_plan(at, state, instruction, site, bounded)? {
            return Ok(plan);
        }
        if let Some(plan) = self.fixed_read_plan(at, instruction, site)? {
            return Ok(plan);
        }
        if bounded {
            return self.bounded_read_plan(at, instruction, site);
        }
        self.fixed_or_masked_plan(at, state, instruction, site)
    }

    /// The plan of an indexed read of a union of arrays at an unbounded key (`unbounded_element_plan`); a key of no
    /// number is a failure of the build.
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
            Val::Int(_) | Val::Number | Val::Real(..) | Val::Integer(_) => {
                self.unbounded_element_plan(at, instruction, site, &key)
            }
            other => Err(format!("an element of a union of arrays at {other:?}")),
        }
    }

    /// Whether a comparison or a guard bounds the read at `at` below its literal's length (`trails::in_bounds`).
    fn bounded_read(
        &self,
        at: usize,
        state: &[Val],
        instruction: WideInstruction,
        site: (u32, u32),
    ) -> bool {
        self.guarded(at)
            || instruction.operand_c().register_index().is_some_and(|key| {
                let holder = ops::holder(&self.context(), at, instruction.register_b());
                trails::in_bounds(
                    state,
                    &self.kinds.relations[at],
                    key,
                    kinds::Bound { site, holder },
                )
            })
    }

    /// The plan of a read whose key is an int32 or absent (`optional_element_plan`), or an unbounded key
    /// (`unbounded_element_plan`); `None` where the key is one a fixed read serves.
    fn keyed_read_plan(
        &mut self,
        at: usize,
        state: &[Val],
        instruction: WideInstruction,
        site: (u32, u32),
        bounded: bool,
    ) -> Result<Option<ClosedPlans>, String> {
        let Ok(key) =
            kinds::operand(&self.context(), state, instruction.operand_c()).map(kinds::index_kind)
        else {
            return Ok(None);
        };
        if let Val::Optional(range, _) = key {
            return self
                .optional_element_plan(at, instruction, site, (&key, range))
                .map(Some);
        }
        let tested = match key {
            Val::Number | Val::Real(..) | Val::Integer(_) => true,
            Val::Int(_) => !bounded && self.module.analysis.facts.grown(site).is_some(),
            _ => false,
        };
        if !tested {
            return Ok(None);
        }
        self.unbounded_element_plan(at, instruction, site, &key)
            .map(Some)
    }

    /// The plan of a read a covered loop's fast copy steps (`stepped_plan`), or of a fixed literal's element at an
    /// index the build fixes that stays in its variable (`held_element`); `None` where neither applies.
    fn fixed_read_plan(
        &mut self,
        at: usize,
        instruction: WideInstruction,
        site: (u32, u32),
    ) -> Result<Option<ClosedPlans>, String> {
        if let Some(plan) = self.stepped_plan(at, site)? {
            return Ok(Some(plan));
        }
        if self.module.analysis.facts.grown(site).is_some() {
            return Ok(None);
        }
        Ok(self
            .held_element(instruction, site)?
            .map(|element_read| ClosedPlans {
                element_read: Some(element_read),
                ..ClosedPlans::default()
            }))
    }

    /// The plan of an element read at a key a comparison bounded below the array's length: one of its values, with no
    /// test; a fixed literal's words, or a growing array's values through its record.
    fn bounded_read_plan(
        &mut self,
        at: usize,
        instruction: WideInstruction,
        site: (u32, u32),
    ) -> Result<ClosedPlans, String> {
        let element = place(0, &self.module.analysis.facts.values(site))?;
        let read = match self.module.analysis.facts.grown(site) {
            Some(_) => {
                let array = usize::from(
                    instruction
                        .operand_b()
                        .register_index()
                        .ok_or("an array of no register")?,
                );
                let values = self.grown_values(array);
                self.indexed_at(at, instruction, element, Some(values))
            }
            None => self.indexed_at(at, instruction, element, None),
        };
        Ok(ClosedPlans {
            element_read: Some(read),
            ..ClosedPlans::default()
        })
    }

    /// The plan of a read of the literal at `(function, pc)` at a key no comparison bounds: at an index the build fixes,
    /// its element's variable or sealed word; at a key masked into the literal, the union of the elements it reaches;
    /// else a tested read (`unbounded_element_plan`).
    fn fixed_or_masked_plan(
        &mut self,
        at: usize,
        state: &[Val],
        instruction: WideInstruction,
        (function, pc): (u32, u32),
    ) -> Result<ClosedPlans, String> {
        let Some(index) = ops::static_index(&self.context(), instruction.operand_c()) else {
            // A key whose range is masked into the literal reads the union of the elements it reaches.
            let Ok(key @ Val::Int(range)) =
                kinds::operand(&self.context(), state, instruction.operand_c())
            else {
                return Ok(ClosedPlans::default());
            };
            if !ops::masked_within(&self.context(), (function, pc), range) {
                return self.unbounded_element_plan(at, instruction, (function, pc), &key);
            }
            let element =
                union::masked_element(&self.context(), (function, pc), ops::masked(range)?)?;
            return Ok(ClosedPlans {
                element_read: Some(self.indexed_at(at, instruction, place(0, &element)?, None)),
                ..ClosedPlans::default()
            });
        };
        let at = match self.held_element(instruction, (function, pc))? {
            Some(at) => at,
            None => {
                let (offset, element) = self.element_at((function, pc), index)?;
                ElementAt::Sealed(place(offset, &element)?)
            }
        };
        Ok(ClosedPlans {
            element_read: Some(at),
            ..ClosedPlans::default()
        })
    }

    /// The variable the element an indexed read of the literal at `site` names stays in (`element_key`), where the
    /// build fixes the index (`ops::static_index`); `None` where it does not, or the element has no variable.
    fn held_element(
        &mut self,
        instruction: WideInstruction,
        site: (u32, u32),
    ) -> Result<Option<ElementAt>, String> {
        let Some(index) = ops::static_index(&self.context(), instruction.operand_c()) else {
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

    /// The address of element `index` of the array literal at `site`, and the element's kind.
    pub(super) fn element_at(
        &self,
        site: (u32, u32),
        index: usize,
    ) -> Result<(usize, Val), String> {
        let kind = self
            .module
            .analysis
            .facts
            .element(site, index)
            .cloned()
            .ok_or("an element no definition wrote")?;
        Ok((index * FIELD_BYTES, kind))
    }

    /// The variable an element of the array literal at `site` stays in, where this function builds
    /// the literal at most once per entry: residual arrays are never written after their
    /// definitions, so a read of the element is the value defined (Static binding), no load.
    pub(super) fn element_key(&self, site: (u32, u32), index: usize, element: &Val) -> Option<Key> {
        let rank = element
            .held_rank()
            .or_else(|| element.is_pointer().then_some(POINTER_ELEMENT))?;
        (site.0 == self.index
            && self.built_once(site.1 as usize)
            && !self.module.analysis.facts.stored(site))
        .then_some(Key::Element(site.1, index, rank))
    }

    /// An element at a key a comparison bounded, of a fixed literal or a growing array's values (`through`): at the
    /// key's own index, or past the register the key is a constant from (`offset_key`), its words folded into the read.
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
        let words = i32::try_from(FIELD_BYTES).unwrap_or(i32::MAX);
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

    /// The plan of an indexed read of `process.argv`: the host reads the argument at the edge into the
    /// result's words (its bytes and length), and the row defines the Static value it is to the build.
    pub(super) fn argument_plan(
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
