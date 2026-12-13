//! The words of array literals whose values the build holds: a constant array is one read-only record or its words
//! written in line, and the holes of `new Array(n)` are `undefined` in the elements' kind.
use super::super::emit::{Emitter, Held};
use super::super::heap::{self, FIELD_BYTES};
use super::super::kinds::{self, RANK_INT32, RANK_NUMBER, Val};
use super::super::lower::Edge;
use super::super::print;
use super::super::register_emit;
use super::place;
use quench_layers::engine::closed;
use quench_layers::engine::closed_code::{self as code, ir};
use quench_runtime::bytecode::Constant;
use quench_runtime::staged::machine::{MachineScalar, Relation};
use quench_runtime::staged::sealed;

/// The most holes of `new Array(n)` written by one store each; past it a loop writes them (`Emitter::holes`), so code
/// grows with no constant `n`: four cache lines of stores.
const UNROLLED_HOLES: usize = 32;

impl Emitter<'_, '_> {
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

    /// The constant array `MakeConstArray` builds at `pc`: its words, each element written as the program constant
    /// it holds (`heap::define_constants` joined their kinds into the site's elements), a text as its string value
    /// where a read may load it (`text_element`). The row then defines the value as the word `allocate_value` takes.
    pub(super) fn constant_array(
        &mut self,
        pc: usize,
        constant: u32,
        count: u16,
    ) -> Result<ir::Value, String> {
        let site = (self.index, pc as u32);
        if let Some(shared) = self.shared_array(site, constant, count) {
            self.keep_constant_elements(site, constant, count)?;
            return Ok(shared);
        }
        let allocated = self.array_at(pc, usize::from(count));
        // An indexed read the build does not hold the key of reads the join of every element (`Facts::values`).
        let joined = self.module.analysis.facts.values(site);
        for index in 0..usize::from(count) {
            let (offset, element) = self.element_at(site, index)?;
            if matches!(element, Val::Text(_)) {
                self.text_element(allocated, offset, &element, &joined)?;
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
        self.keep_constant_elements(site, constant, count)?;
        Ok(allocated)
    }

    /// Writes the text `element` at `offset` of the constant array `allocated` where the join of its elements `joined`
    /// is a string value a read at a key the build does not hold loads: its string value's read-only data. Where the
    /// join is the text itself, every read folds to it, and no word is written.
    fn text_element(
        &mut self,
        allocated: ir::Value,
        offset: usize,
        element: &Val,
        joined: &Val,
    ) -> Result<(), String> {
        if joined.whole() {
            return Ok(());
        }
        let string = print::string(self, Held::Known, element)?;
        closed::element_write(self.b, allocated, place(offset, joined)?, string);
        Ok(())
    }

    /// Defines the variable each element of the constant array at `site` stays in (`element_key`) as its constant, where
    /// it has one: a read at an index the build fixes takes the element from there (`held_element`), as it takes one a
    /// `DefineElement` kept. A shared array's words are static data, so its elements are kept the same way.
    fn keep_constant_elements(
        &mut self,
        site: (u32, u32),
        constant: u32,
        count: u16,
    ) -> Result<(), String> {
        for index in 0..usize::from(count) {
            let (_, element) = self.element_at(site, index)?;
            let Some(key) = self.element_key(site, index, &element) else {
                continue;
            };
            let word = match (self.constant_held(constant as usize + index)?, element.held_rank()) {
                (Held::Number(value, from), Some(rank)) => self.widen(value, from, rank),
                (Held::Boolean(byte), None) if element == Val::Boolean => byte,
                (Held::Pointer(value), None) if element.is_pointer() => value,
                _ => continue,
            };
            let var = self.vars.get(self.b, key);
            self.b.def_var(var, word);
        }
        Ok(())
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

    /// The word a hole of a growing array of `element` holds, which `Edge::ArrayReserve` fills the holes it grows with:
    /// `undefined` among objects (`register_emit::UNDEFINED_WORD`), the absent word of an int32-or-absent
    /// (`Val::Optional`, `closed_code::ABSENT_INT32`), the NaN of a binary64 `undefined` (`Val::NumberOptional`).
    pub(super) fn hole_word(&mut self, element: &Val) -> Result<ir::Value, String> {
        let bits = match element {
            kind if kind.is_pointer() => register_emit::UNDEFINED_WORD,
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
        self.edge_call(Edge::ArrayReserve, &[allocated, key, absent, absent]);
        let length_place = sealed::Place::word(heap::GROWN_LENGTH, sealed::Held::Int32);
        closed::field_write(self.b, allocated, length_place, length);
        Ok(allocated)
    }

    /// The array `new Array(n)` at `pc` builds: `n` words (`heap::literal_length`), each hole `undefined` as its
    /// elements' kind holds it (`register_emit::UNDEFINED_WORD` among objects, `Val::Nullish`; an int32's NaN,
    /// `Val::NumberOptional`; an int32's absent word, `Val::Optional`); elements no store
    /// fills hold no word. Past `UNROLLED_HOLES` a loop writes them, which C's `memset` of a large array is.
    pub(in crate::aot::residual) fn holes(&mut self, pc: usize) -> Result<ir::Value, String> {
        let site = (self.index, pc as u32);
        let analysis = &self.module.analysis;
        let length = heap::literal_length(&analysis.bodies, &analysis.facts, site)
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
            kind if kind.is_pointer() => {
                code::constant(self.b, self.module.pointer, register_emit::UNDEFINED_WORD)
            }
            Val::Optional(..) => code::constant(self.b, ir::types::I64, code::ABSENT_INT32),
            Val::NumberOptional(_) => code::number(self.b, f64::NAN),
            kind => return Err(format!("a hole of an array of {kind:?}")),
        };
        self.write_holes(allocated, length, &element, hole)?;
        Ok(allocated)
    }

    /// Writes `hole` to the `length` elements of `allocated` of kind `element`: one store each up to `UNROLLED_HOLES`,
    /// then a loop.
    fn write_holes(
        &mut self,
        allocated: ir::Value,
        length: usize,
        element: &Val,
        hole: ir::Value,
    ) -> Result<(), String> {
        if length > UNROLLED_HOLES {
            self.fill_words(allocated, length, place(0, element)?, hole);
            return Ok(());
        }
        for index in 0..length {
            closed::element_write(
                self.b,
                allocated,
                place(index * FIELD_BYTES, element)?,
                hole,
            );
        }
        Ok(())
    }

    /// Writes `value` to each of the `count` words from `base`, through `slot` (the place of word 0), by a loop.
    fn fill_words(&mut self, base: ir::Value, count: usize, slot: sealed::Place, value: ir::Value) {
        let pointer = self.module.pointer;
        let end = code::offset(self.b, base, (count * FIELD_BYTES) as i64);
        let (body, done) = (self.b.create_block(), self.b.create_block());
        let at = self.b.append_block_param(body, pointer);
        code::jump(self.b, body, &[base]);
        self.b.switch_to_block(body);
        closed::element_write(self.b, at, slot, value);
        let next = code::offset(self.b, at, FIELD_BYTES as i64);
        let more = code::scalar_machine(self.b).raw_compare(Relation::UnsignedLess, next, end);
        code::branch_with(self.b, more, (body, &[next]), done);
        self.b.switch_to_block(done);
    }
}
