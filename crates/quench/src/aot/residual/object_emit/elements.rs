//! Indexed reads of array literals and growing arrays in a residual function (`object_emit`): the read's
//! plan from the key's kind, its guard and its element's place.
use super::*;

impl Emitter<'_, '_> {
    /// The variable an element of the array literal at `site` stays in, where this function builds
    /// the literal at most once per entry: residual arrays are never written after their
    /// definitions, so a read of the element is the value defined (Static binding), no load.
    pub(in crate::aot::residual) fn element_key(&self, site: (u32, u32), index: usize, element: &Val) -> Option<Key> {
        let rank = element.held_rank().or_else(|| {
            element
                .is_pointer()
                .then_some(super::super::lower::POINTER_ELEMENT)
        })?;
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
        let rep = super::super::register_emit::rep_of(match element.held_rank() {
            Some(rank) => Held::Number(self.b.use_var(var), rank),
            None => Held::Pointer(self.b.use_var(var)),
        });
        Ok(Some(ElementAt::Known(
            rep.0.ok_or("an element of no word")?,
            rep.1,
        )))
    }

    /// The plan of an indexed read of an array literal at the index the build fixes (`ops::static_index`): the
    /// variable it stays in, or its sealed word; an argument of `process.argv` is the host's (`argument_plan`).
    pub(in crate::aot::residual) fn element_plan(
        &mut self,
        at: usize,
        state: &[Val],
        instruction: WideInstruction,
    ) -> Result<ClosedPlans, String> {
        if instruction.op().stores_element() {
            return self.element_store_plan(at, state, instruction);
        }
        if self.whole_array_read(at, state, instruction)? {
            let placeholder = code::constant(self.b, self.module.pointer, 0);
            return Ok(ClosedPlans {
                element_read: Some(ElementAt::Known(placeholder, Rep::Static)),
                ..ClosedPlans::default()
            });
        }
        let Some((site, shared)) = self.read_site(state, instruction)? else {
            return self.argument_plan(at, state, instruction);
        };
        if shared && !self.guarded(at) {
            return self.union_read_plan(at, state, instruction, site);
        }
        let bounded = self.read_bounded(at, state, instruction, site);
        self.literal_read_plan(at, state, instruction, site, bounded)
    }

    /// Whether the read at `at` takes a whole value of a text: a value the build holds whole (a text every element it
    /// reaches is) loads nothing.
    fn whole_array_read(
        &self,
        at: usize,
        state: &[Val],
        instruction: WideInstruction,
    ) -> Result<bool, String> {
        let read = self
            .after(at)?
            .get(usize::from(instruction.result_register()))
            .cloned()
            .ok_or("a read past the frame")?;
        Ok(read.whole()
            && matches!(
                kinds::operand(&self.context(), state, instruction.operand_b()),
                Ok(Val::Array(..))
            ))
    }

    /// The array an indexed read reads from: a literal's site, or a union of growing arrays' sites with `true`; `None`
    /// where the operand is no array.
    fn read_site(
        &self,
        state: &[Val],
        instruction: WideInstruction,
    ) -> Result<Option<((u32, u32), bool)>, String> {
        Ok(
            match kinds::operand(&self.context(), state, instruction.operand_b()) {
                Ok(Val::Array(function, pc)) => Some(((function, pc), false)),
                Ok(Val::Arrays(sites)) => Some((
                    super::super::union::union_site(&self.module.analysis.facts, &sites.get())?,
                    true,
                )),
                _ => None,
            },
        )
    }

    /// The plan of an indexed read of a union of growing arrays at a key no guard bounds: an int32 or binary64 key is
    /// tested against the union's length (`unbounded_element_plan`).
    fn union_read_plan(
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

    /// Whether an index is bounded below the literal's length here: the point is guarded, or the relations of this point
    /// bound the key (`trails::in_bounds`).
    fn read_bounded(
        &self,
        at: usize,
        state: &[Val],
        instruction: WideInstruction,
        site: (u32, u32),
    ) -> bool {
        self.guarded(at)
            || instruction.operand_c().register_index().is_some_and(|key| {
                let holder =
                    super::super::ops::holder(&self.context(), at, instruction.register_b());
                trails::in_bounds(
                    state,
                    &self.kinds.relations[at],
                    key,
                    kinds::Bound { site, holder },
                )
            })
    }

    /// The plan of a read of a literal (or a growing array's values) at a key the build leaves to the tests below: a key
    /// a test decides (`tested_key_plan`), a covered access the fast copy steps, a held element, else a bounded or
    /// fixed or masked read.
    fn literal_read_plan(
        &mut self,
        at: usize,
        state: &[Val],
        instruction: WideInstruction,
        site: (u32, u32),
        bounded: bool,
    ) -> Result<ClosedPlans, String> {
        if let Some(plan) = self.tested_key_plan(at, state, instruction, site, bounded)? {
            return Ok(plan);
        }
        // A covered access the fast copy steps reads at its stepped address (`loop_step`).
        if let Some(plan) = self.stepped_plan(at, site)? {
            return Ok(plan);
        }
        // A fixed literal's element at an index the build fixes stays in its variable, guarded or not.
        if self.module.analysis.facts.grown(site).is_none() {
            if let Some(element_at) = self.held_element(instruction, site)? {
                return Ok(ClosedPlans {
                    element_read: Some(element_at),
                    ..ClosedPlans::default()
                });
            }
        }
        if bounded {
            return self.bounded_read_plan(at, instruction, site);
        }
        self.fixed_or_masked_plan(at, state, instruction, site)
    }

    /// The plan of a read at a key a test decides: an optional key (`Val::Optional`) reads its element or `undefined`;
    /// a Number key, or a growing array's int32 key no comparison bounded, is tested (`ops::element`). `None` for a
    /// key the build fixes or masks.
    fn tested_key_plan(
        &mut self,
        at: usize,
        state: &[Val],
        instruction: WideInstruction,
        site: (u32, u32),
        bounded: bool,
    ) -> Result<Option<ClosedPlans>, String> {
        // A key that is an int32 in the literal's bounds or absent reads its element or `undefined` (`Val::Optional`).
        if let Ok(key @ Val::Optional(range, _)) =
            kinds::operand(&self.context(), state, instruction.operand_c()).map(kinds::index_kind)
        {
            return self
                .optional_element_plan(at, instruction, site, (&key, range))
                .map(Some);
        }
        match kinds::operand(&self.context(), state, instruction.operand_c()).map(kinds::index_kind)
        {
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

    /// The plan of an index a comparison bounded below the array's length: one of the literal's values, with no test:
    /// a fixed literal's words, or a growing array's values through its record.
    fn bounded_read_plan(
        &mut self,
        at: usize,
        instruction: WideInstruction,
        site: (u32, u32),
    ) -> Result<ClosedPlans, String> {
        let element = place(0, &self.module.analysis.facts.values(site))?;
        let element_at = match self.module.analysis.facts.grown(site) {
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
            element_read: Some(element_at),
            ..ClosedPlans::default()
        })
    }

    /// The plan of a read at a key no static index fixes: a key masked into the literal reads the union of the elements
    /// it reaches; any other int32 key is tested (`unbounded_element_plan`).
    fn masked_key_plan(
        &mut self,
        at: usize,
        state: &[Val],
        instruction: WideInstruction,
        (function, pc): (u32, u32),
    ) -> Result<ClosedPlans, String> {
        // A key whose range is masked into the literal reads the union of the elements it reaches.
        let Ok(key @ Val::Int(range)) =
            kinds::operand(&self.context(), state, instruction.operand_c())
        else {
            return Ok(ClosedPlans::default());
        };
        if !ops::masked_within(&self.context(), (function, pc), range) {
            return self.unbounded_element_plan(at, instruction, (function, pc), &key);
        }
        let element = super::super::union::masked_element(
            &self.context(),
            (function, pc),
            ops::masked(range)?,
        )?;
        Ok(ClosedPlans {
            element_read: Some(self.indexed_at(at, instruction, place(0, &element)?, None)),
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
            return self.masked_key_plan(at, state, instruction, (function, pc));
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
}
