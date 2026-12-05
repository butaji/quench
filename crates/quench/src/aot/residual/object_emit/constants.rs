//! Constant arrays of a residual function: a literal of program constants is one read-only record shared by its
//! evaluations (`heap::Facts::shared`), else its words written element by element as the constants they hold.
use super::*;
use quench_runtime::bytecode::Constant;

impl Emitter<'_, '_> {
    /// The constant array `MakeConstArray` builds at `pc`: its words, each element written as the program constant
    /// it holds (`heap::define_constants` joined their kinds into the site's elements). The row then defines the
    /// value as the word `allocate_value` takes.
    pub(super) fn constant_array(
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
}
