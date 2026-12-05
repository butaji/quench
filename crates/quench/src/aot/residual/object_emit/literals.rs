//! Literal definitions of a residual function: the element a row that allocates nothing defines, an object literal's
//! keys written to their fields, and a concatenation's pieces captured as the operands of a `+`.
use super::super::heap;
use super::*;
use quench_layers::engine::closed::{ElementWrite, Rep};

impl Emitter<'_, '_> {
    /// The plan of a literal row that allocates nothing: the element an array's definition writes, its sealed place
    /// and the variable kept for it where the build holds the element in one.
    pub(super) fn element_write_plan(
        &mut self,
        state: &[Val],
        instruction: WideInstruction,
    ) -> Result<ClosedPlans, String> {
        let Val::Array(function, at) = kinds::register(state, instruction.register_b())? else {
            return Err("an element of no array".into());
        };
        let index = instruction.imm() as usize;
        let (offset, element) = self.element_at((function, at), index)?;
        let kind = kinds::register(state, instruction.register_a())?;
        let widen = element_definition_widen(&kind, &element)?;
        let kept = self
            .element_key((function, at), index, &element)
            .map(|key| self.vars.get(self.b, key));
        Ok(ClosedPlans {
            element_write: Some(ElementWrite {
                place: place(offset, &element)?,
                widen,
                kept,
            }),
            ..ClosedPlans::default()
        })
    }

    /// The plan of an object literal's keys: its object allocated as a construction's is (`object_of`), then each
    /// key's value written to its field of the class (`literal_field`).
    pub(super) fn object_literal_plan(
        &mut self,
        pc: usize,
        state: &[Val],
        instruction: WideInstruction,
    ) -> Result<ClosedPlans, String> {
        let class = self.object_class(pc)?;
        let allocated = self.object_of(pc, class);
        let (site, values) = heap::object_literal(instruction).ok_or("no object literal")?;
        let atoms = self
            .module
            .program
            .object_site_atoms(site)
            .ok_or("an object literal of no shape")?;
        for (atom, register) in atoms.iter().zip(values) {
            self.literal_field(state, allocated, class, *atom, register)?;
        }
        Ok(allocated_plan(allocated))
    }

    /// Writes the value of an object literal's key `atom`, held in `register`, into its field of `class` in the
    /// allocated object, as a store would write it. A field that holds its value whole takes no write.
    fn literal_field(
        &mut self,
        state: &[Val],
        allocated: ir::Value,
        class: u32,
        atom: u32,
        register: u16,
    ) -> Result<(), String> {
        let (offset, field) = self.field_of(&Val::Object(class), atom)?;
        if field.whole() {
            return Ok(());
        }
        let place = place(offset, &field)?;
        let kind = kinds::register(state, register)?;
        let held = match kind {
            Val::Null => Held::Pointer(code::constant(self.b, self.module.pointer, 0)),
            _ => self.read(usize::from(register), &kind),
        };
        let held = self.conform(held, &kind, &field)?;
        let word = match (held, field.held_rank()) {
            (Held::Number(value, from), Some(rank)) => self.widen(value, from, rank),
            (Held::Pointer(value), None) if field.is_pointer() => value,
            _ => return Err(format!("a literal's {kind:?} in a field of {field:?}")),
        };
        closed::field_write(self.b, allocated, place, word);
        Ok(())
    }

    /// The plan of a concatenation the build holds as Static pieces (`Val::Concat`): each part's value captured as its
    /// piece, as a `+`'s operands are (`Emitter::concat_plan`).
    pub(super) fn concat_window_plan(
        &mut self,
        pc: usize,
        state: &[Val],
        window: RegisterWindow,
    ) -> Result<ClosedPlans, String> {
        for at in 0..window.count {
            let register = window.base + at;
            let kind = kinds::register(state, register)?;
            let held = self.read(usize::from(register), &kind);
            self.capture(pc as u32, at as u8, held, &kind);
        }
        let placeholder = code::constant(self.b, self.module.pointer, 0);
        Ok(ClosedPlans {
            host: Some((placeholder, Rep::Static)),
            ..ClosedPlans::default()
        })
    }
}

/// Whether a definition of kind `kind` widens to the word of its `element` (`closed::widened`): an int32 does, and
/// a value of the element's own representation does not.
fn element_definition_widen(kind: &Val, element: &Val) -> Result<bool, String> {
    match (kind.held_rank(), element.held_rank()) {
        (Some(from), Some(to)) if from == to => Ok(false),
        (Some(RANK_INT32), Some(_)) => Ok(true),
        (None, None) if kind.is_pointer() && element.is_pointer() => Ok(false),
        _ => Err(format!("an element of {kind:?} in an array of {element:?}")),
    }
}
