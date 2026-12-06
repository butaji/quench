//! Array construction in a residual function (`object_emit`): literals of constant words, growing records,
//! holes, and the arguments of `process.argv`, each array's words laid out at the places its kinds fix.
use super::*;

impl Emitter<'_, '_> {
    /// `process.argv[index]`: the edge row's bytes and length.
    fn argument(&mut self, state: &[Val], instruction: WideInstruction) -> Result<Held, String> {
        let (Held::Number(index, rank), _) = self.operand(state, instruction.operand_c())? else {
            return Err("an argument index that is no number".into());
        };
        let index = self.widen(index, rank, RANK_NUMBER);
        let pointer = self.module.pointer;
        let length_at = self.length_slot();
        let entry = self.module.entry_path.clone();
        let entry_length = code::constant(self.b, pointer, entry.len() as i64);
        let entry = self.data.address(self.b, entry, pointer);
        let bytes = self.edge_call(Edge::Argument, &[index, length_at, entry, entry_length])[0];
        let length = code::slot_word(self.b, pointer, length_at);
        Ok(Held::Bytes(bytes, length))
    }

    /// The address of element `index` of the array literal at `site`, and the element's kind.
    pub(in crate::aot::residual) fn element_at(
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

    /// The constant array `MakeConstArray` builds at `pc`: its words, each element written as the program constant
    /// it holds (`heap::define_constants` joined their kinds into the site's elements), but a text the build holds,
    /// which every read of it folds to (no word is read). The row then defines the value as the word `allocate_value`
    /// takes.
    pub(in crate::aot::residual) fn constant_array(
        &mut self,
        pc: usize,
        constant: u32,
        count: u16,
    ) -> Result<ir::Value, String> {
        let site = (self.index, pc as u32);
        if let Some(shared) = self.shared_array(site, constant, count) {
            return Ok(shared);
        }
        let allocated = self.array_at(pc, usize::from(count));
        for index in 0..usize::from(count) {
            let (offset, element) = self.element_at(site, index)?;
            if matches!(element, Val::Text(_)) {
                continue;
            }
            let held = self.constant_held(constant as usize + index)?;
            let word = match (held, element.held_rank()) {
                (Held::Number(value, from), Some(rank)) => self.widen(value, from, rank),
                (Held::Boolean(byte), None) if element == Val::Boolean => byte,
                (Held::Pointer(value), None) if element.is_pointer() => value,
                _ => return Err(format!("a constant of an element of {element:?}")),
            };
            closed::element_write(self.b, allocated, place(offset, &element)?, word);
        }
        Ok(allocated)
    }

    /// The one read-only record every evaluation of the constant array at `site` is (`heap::Facts::shared`): its
    /// words as `constant_array` writes them, laid out at build time. `None` where its arrays are values apart, or an
    /// element is held as a word of its own (an int32-or-absent one).
    fn shared_array(&mut self, site: (u32, u32), constant: u32, count: u16) -> Option<ir::Value> {
        let facts = &self.module.analysis.facts;
        if !facts.shared(site) {
            return None;
        }
        let mut bytes = Vec::with_capacity(usize::from(count) * FIELD_BYTES);
        for index in 0..usize::from(count) {
            let element = facts.element(site, index)?;
            let word: u64 = match (
                self.module
                    .program
                    .constants
                    .get(constant as usize + index)?,
                element.held_rank(),
            ) {
                (Constant::Number(number), Some(RANK_INT32)) if kinds::is_int32(*number) => {
                    *number as i32 as i64 as u64
                }
                (Constant::Number(number), Some(RANK_NUMBER)) => number.to_bits(),
                (Constant::Boolean(value), None) if *element == Val::Boolean => u64::from(*value),
                (Constant::Null, None) if element.is_pointer() => 0,
                _ => return None,
            };
            bytes.extend_from_slice(&word.to_le_bytes());
        }
        let pointer = self.module.pointer;
        Some(self.data.words(self.b, bytes, pointer))
    }

    /// The value of program constant `index` as its element holds it: an int32 or binary64 Number, a boolean's byte,
    /// or `null`'s word.
    fn constant_held(&mut self, index: usize) -> Result<Held, String> {
        let program = self.module.program;
        let pointer = self.module.pointer;
        Ok(match program.constants.get(index) {
            Some(Constant::Number(number)) if kinds::is_int32(*number) => Held::Number(
                code::constant(self.b, ir::types::I32, *number as i64),
                RANK_INT32,
            ),
            Some(Constant::Number(number)) => {
                Held::Number(code::number(self.b, *number), RANK_NUMBER)
            }
            Some(Constant::Boolean(value)) => {
                Held::Boolean(code::constant(self.b, ir::types::I8, i64::from(*value)))
            }
            Some(Constant::Null) => Held::Pointer(code::constant(self.b, pointer, 0)),
            _ => return Err(format!("a constant array of constant {index}")),
        })
    }

    /// The array the literal or construction at `pc` builds with `length` elements: a growing array is its record
    /// (length, values' address, capacity), empty, which the push edge grows; any other its words.
    pub(in crate::aot::residual) fn array_at(&mut self, pc: usize, length: usize) -> ir::Value {
        if self
            .module
            .analysis
            .facts
            .grown((self.index, pc as u32))
            .is_none()
        {
            return self.allocate(pc, length.max(1) * FIELD_BYTES, 0);
        }
        // The record holds its first values past its own words (`heap::INLINE_VALUES`): an array of a few pushes never
        // grows, and the record's one allocation is its values'. Every word is written, since a stack or region object
        // starts unzeroed and the marking reads every word of the record.
        let words = GROWN_WORDS + INLINE_VALUES;
        let allocated = self.allocate(pc, words * FIELD_BYTES, words);
        let pointer = self.module.pointer;
        let zero = code::constant(self.b, pointer, 0);
        let values = code::offset(self.b, allocated, (GROWN_WORDS * FIELD_BYTES) as i64);
        let capacity = code::constant(self.b, pointer, INLINE_VALUES as i64);
        for word in 0..words {
            let value = match word {
                GROWN_VALUES => values,
                GROWN_CAPACITY => capacity,
                _ => zero,
            };
            closed::field_write(
                self.b,
                allocated,
                sealed::Place::word(word, sealed::Held::Word),
                value,
            );
        }
        allocated
    }

    /// The array `new Array(n)` at `pc` builds: `n` words (`heap::literal_length`), each hole `undefined` as its
    /// elements' kind holds it (`register_emit::UNDEFINED_WORD` among objects, `Val::Nullish`; an int32's NaN,
    /// `Val::NumberOptional`; an int32's absent word, `Val::Optional`); elements no store
    /// fills hold no word.
    /// The word a hole of a growing array of `element` holds, which `Edge::ArrayReserve` fills the holes it grows with:
    /// `undefined` among objects (`register_emit::UNDEFINED_WORD`), the absent word of an int32-or-absent
    /// (`Val::Optional`, `closed_code::ABSENT_INT32`), the NaN of a binary64 `undefined` (`Val::NumberOptional`).
    pub(in crate::aot::residual) fn hole_word(&mut self, element: &Val) -> Result<ir::Value, String> {
        let bits = match element {
            kind if kind.is_pointer() => super::super::register_emit::UNDEFINED_WORD,
            Val::Optional(..) => code::ABSENT_INT32,
            Val::NumberOptional(_) => f64::NAN.to_bits() as i64,
            kind => return Err(format!("a hole of a growing array of {kind:?}")),
        };
        Ok(code::constant(self.b, ir::types::I64, bits))
    }

    /// The growing array `new Array(n)` at `pc` builds for an `n` known only at run time: its record, then `n + 1`
    /// holes through the growth edge (`Edge::ArrayReserve`, which holds an index at `n`), then its length word
    /// takes `n`, so the extra hole is past the length. `n` is the int32 in `length`.
    pub(in crate::aot::residual) fn ranged_holes(
        &mut self,
        pc: usize,
        length: Held,
    ) -> Result<ir::Value, String> {
        let Held::Number(length, RANK_INT32) = length else {
            return Err("a ranged array of no int32 length".into());
        };
        let allocated = self.array_at(pc, 0);
        let key = code::sign_extended(self.b, length);
        let element = self.module.analysis.facts.values((self.index, pc as u32));
        let absent = self.hole_word(&element)?;
        self.edge_call(Edge::ArrayReserve, &[allocated, key, absent]);
        let length_place =
            sealed::Place::word(super::super::heap::GROWN_LENGTH, sealed::Held::Int32);
        closed::field_write(self.b, allocated, length_place, length);
        Ok(allocated)
    }

    pub(in crate::aot::residual) fn holes(&mut self, pc: usize) -> Result<ir::Value, String> {
        let site = (self.index, pc as u32);
        let analysis = &self.module.analysis;
        let length = super::super::heap::literal_length(&analysis.bodies, &analysis.facts, site)
            .ok_or("an array construction of no length")?;
        // Every word in the kind of all elements, which an indexed read or store takes (`Facts::values`).
        let element = analysis.facts.values(site);
        let allocated = self.array_at(pc, length);
        // `new Array()` has no hole: an empty literal, which the push edge grows where it is pushed.
        if length == 0 {
            return Ok(allocated);
        }
        let hole = match &element {
            kind if kind.whole() || *kind == Val::Unset => return Ok(allocated),
            kind if kind.is_pointer() => code::constant(
                self.b,
                self.module.pointer,
                super::super::register_emit::UNDEFINED_WORD,
            ),
            Val::Optional(..) => code::constant(self.b, ir::types::I64, code::ABSENT_INT32),
            Val::NumberOptional(_) => code::number(self.b, f64::NAN),
            kind => return Err(format!("a hole of an array of {kind:?}")),
        };
        for index in 0..length {
            closed::element_write(
                self.b,
                allocated,
                place(index * FIELD_BYTES, &element)?,
                hole,
            );
        }
        Ok(allocated)
    }

    /// The plan of an indexed read of `process.argv`: the host reads the argument at the edge into the
    /// result's words (its bytes and length), and the row defines the Static value it is to the build.
    pub(in crate::aot::residual) fn argument_plan(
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
