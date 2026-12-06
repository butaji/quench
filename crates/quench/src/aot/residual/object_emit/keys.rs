//! Reads at a key a test decides in a residual function (`object_emit`): an optional key's element or
//! `undefined`, an unbounded key tested against the length, and the hole a read past the literal takes.
use super::*;

impl Emitter<'_, '_> {
    /// The plan of an element read at a key that is an int32 or absent (`Val::Optional`): the key's int32 and its tag
    /// (the word's low half, `closed_code::optional_present`), and the word of `undefined` in the result's kind, which the read selects
    /// where the key is absent.
    pub(in crate::aot::residual) fn optional_element_plan(
        &mut self,
        at: usize,
        instruction: WideInstruction,
        site: (u32, u32),
        (key, range): (&Val, quench_runtime::typed_ir::IntRange),
    ) -> Result<ClosedPlans, String> {
        let element =
            super::super::union::masked_element(&self.context(), site, ops::masked(range)?)?;
        let result = self.after(at)?[usize::from(instruction.result_register())].clone();
        let absent = self.absent_hole(&element, &result)?.ok_or_else(|| {
            format!("an element of {element:?} read as {result:?} at an absent key")
        })?;
        let slot = usize::from(
            instruction
                .operand_c()
                .register_index()
                .ok_or("an absent key of no register")?,
        );
        let Held::Number(word, RANK_OPTIONAL) = self.read(slot, key) else {
            return Err("an absent key of no int32-or-absent word".into());
        };
        let (index, present) = (
            code::truncated(self.b, word),
            code::optional_present(self.b, word),
        );
        Ok(ClosedPlans {
            element_read: Some(ElementAt::Optional {
                element: place(0, &element)?,
                index,
                present,
                absent,
                through: None,
            }),
            ..ClosedPlans::default()
        })
    }

    /// The plan of an element read at an int32 key no fact bounds into the literal (`ops::element`): the key tested
    /// against the literal's length (`closed_code::bounded_index`), its element where it lies inside, else `undefined`
    /// in the result's kind.
    pub(in crate::aot::residual) fn unbounded_element_plan(
        &mut self,
        at: usize,
        instruction: WideInstruction,
        site: (u32, u32),
        key: &Val,
    ) -> Result<ClosedPlans, String> {
        let analysis = &self.module.analysis;
        let grown = analysis.facts.grown(site).is_some();
        let fixed = super::super::heap::literal_length(&analysis.bodies, &analysis.facts, site);
        let element = analysis.facts.values(site);
        let absent = self.absent_past_literal(at, instruction, &element)?;
        let array = usize::from(
            instruction
                .operand_b()
                .register_index()
                .ok_or("an array of no register")?,
        );
        let length = self.literal_length_value(grown, fixed, array)?;
        let slot = usize::from(
            instruction
                .operand_c()
                .register_index()
                .ok_or("a key of no register")?,
        );
        let (index, present) = self.key_index(slot, key, grown, length)?;
        Ok(ClosedPlans {
            element_read: Some(ElementAt::Optional {
                element: place(0, &element)?,
                index,
                present,
                absent,
                through: grown.then(|| self.grown_values(array)),
            }),
            ..ClosedPlans::default()
        })
    }

    /// The length an unbounded read tests its key against: a literal's count, Static; a growing array's, its header's
    /// length word.
    fn literal_length_value(
        &mut self,
        grown: bool,
        fixed: Option<usize>,
        array: usize,
    ) -> Result<ir::Value, String> {
        match (grown, fixed) {
            (false, Some(length)) => Ok(code::constant(self.b, ir::types::I32, length as i64)),
            (true, _) => Ok(self.grown_length(array)),
            (false, None) => Err("an element read of no literal".into()),
        }
    }

    /// The hole a read past the literal takes, as the result's kind holds it.
    fn absent_past_literal(
        &self,
        at: usize,
        instruction: WideInstruction,
        element: &Val,
    ) -> Result<closed::Absent, String> {
        let result = self.after(at)?[usize::from(instruction.result_register())].clone();
        self.absent_hole(element, &result)?
            .ok_or_else(|| format!("an element of {element:?} read as {result:?} past the literal"))
    }

    /// The hole a read past an element of `element` takes, as a result of kind `result` holds it (`closed::Absent`);
    /// `None` where the result's kind holds no hole of that element.
    fn absent_hole(&self, element: &Val, result: &Val) -> Result<Option<closed::Absent>, String> {
        Ok(match result {
            kind if kind.is_pointer() && element.is_pointer() => Some(closed::Absent::Word(
                self.module.pointer,
                super::super::register_emit::UNDEFINED_WORD,
            )),
            // An int32-or-absent element's hole is its absent word, a binary64's NaN: the result holds it as the
            // element does.
            Val::Optional(..) | Val::NumberOptional(_)
                if element.held_rank() == result.held_rank() =>
            {
                Some(absent_word(element)?)
            }
            // An int32 element read where the key may lie past the literal is its sign-extended word, the hole
            // `ABSENT_INT32` (`closed::held_as_absent`).
            Val::Optional(..) if element.held_rank() == Some(RANK_INT32) => {
                Some(closed::Absent::Word(ir::types::I64, code::ABSENT_INT32))
            }
            _ => None,
        })
    }

    /// The index a read of a growing array or a fixed literal takes at `key` (in frame slot `slot`) against `length`, and
    /// whether it lies in the array. A growing array's element is read in the branch the test takes, so its index stays
    /// unclamped there; a fixed literal's load clamps to 0 where absent, so it needs no branch. An `Integer` key is
    /// integral already, so it takes no integrality test (`closed_code::integer_index`).
    fn key_index(
        &mut self,
        slot: usize,
        key: &Val,
        grown: bool,
        length: ir::Value,
    ) -> Result<(ir::Value, ir::Value), String> {
        Ok(match (self.read(slot, key), grown) {
            (Held::Number(number, super::super::kinds::RANK_NUMBER), _)
                if matches!(key, Val::Integer(_)) =>
            {
                code::integer_index(self.b, number, length)
            }
            (Held::Number(number, super::super::kinds::RANK_INT32), true) => {
                (number, code::in_bounds(self.b, number, length))
            }
            (Held::Number(number, super::super::kinds::RANK_INT32), false) => {
                code::bounded_index(self.b, number, length)
            }
            (Held::Number(number, super::super::kinds::RANK_NUMBER), true) => {
                code::number_test(self.b, number, length)
            }
            (Held::Number(number, super::super::kinds::RANK_NUMBER), false) => {
                code::bounded_number_index(self.b, number, length)
            }
            _ => return Err("an element key of no number".into()),
        })
    }
}

/// The word a hole of an array of numeric `element` holds, which a read past it takes: an int32-or-absent's absent word
/// (`closed_code::ABSENT_INT32`), a binary64's NaN.
fn absent_word(element: &Val) -> Result<closed::Absent, String> {
    match element.held_rank() {
        Some(RANK_OPTIONAL) => Ok(closed::Absent::Word(ir::types::I64, code::ABSENT_INT32)),
        Some(RANK_NUMBER) => Ok(closed::Absent::Nan),
        _ => Err(format!("a hole of an array of {element:?}")),
    }
}
