//! The literals of a residual function and the element writes into them: an allocation's words, an object literal's
//! fields, and the push or the sealed place of an element a definition writes.
use super::super::emit::{Emitter, Held};
use super::super::heap;
use super::super::kinds::{self, RANK_INT32, Val};
use super::super::lower::{self, Key};
use super::{place, property_place};
use quench_layers::engine::closed::{self, ClosedPlans, ElementWrite, Rep};
use quench_layers::engine::closed_code::{self as code, ir};
use quench_runtime::bytecode::{RegisterWindow, WideInstruction};
use quench_runtime::staged::Allocation;

impl Emitter<'_, '_> {
    /// The plan of an array literal's row (`closed::ClosedPlans`): the words its allocation takes (an
    /// arena block, or a stack slot where the function builds it at most once), or the sealed place and
    /// kept variable of the element a definition writes. A literal row that allocates nothing defines an element.
    pub(in crate::aot::residual) fn literal_plan(
        &mut self,
        pc: usize,
        state: &[Val],
        instruction: WideInstruction,
    ) -> Result<ClosedPlans, String> {
        match Allocation::decode(instruction, &[]) {
            Some((_, allocation)) => self.allocation_plan(pc, state, instruction, allocation),
            None => self.element_write_plan(state, instruction),
        }
    }

    /// The plan of the row that allocates `allocation` at `pc`; a row that defines no allocation plans nothing.
    fn allocation_plan(
        &mut self,
        pc: usize,
        state: &[Val],
        instruction: WideInstruction,
        allocation: Allocation,
    ) -> Result<ClosedPlans, String> {
        let allocated = match allocation {
            // A table is an object of its site's class, each field `nil` until its first store (`table_at`).
            allocation if super::super::bodies::is_table(allocation) => self.table_at(pc)?,
            // A growing array is its record (length, values' address, capacity), empty: the push edge grows it.
            Allocation::Array { length, .. } => self.array_at(pc, length as usize),
            // An empty object literal is an object of its site's class (`Bodies::literal_class`), allocated as a
            // construction's is; its definitions then write its fields' places.
            Allocation::Empty => self.object_at(pc)?,
            // An object literal of keys is an object of its site's class, each key's value written to its field's
            // place as a store would write it, but a default a callee overwrites first (`Bodies::overwritten`).
            Allocation::ObjectPair { .. } | Allocation::ObjectLiteral { .. } => {
                self.object_literal(pc, state, instruction)?
            }
            // A constant array is its site's words, each element written as the program constant it holds (`constant_array`).
            Allocation::ConstArray { constant, count } => {
                self.constant_array(pc, constant, count)?
            }
            // A bound closure is its maker's record (`Facts::bound`): this function's.
            Allocation::Closure { function } if self.module.analysis.facts.bound(function) => {
                self.record_of(self.index)
            }
            // A concatenation the build holds as Static pieces (`Val::Concat`).
            Allocation::Concat { window } => return self.concat_pieces_plan(pc, state, window),
            // A literal whose matcher reads its `lastIndex` starts a new object of 0 (`regexp_edges`).
            Allocation::RegExp { site, .. } => return self.regexp_plan(site),
            _ => return Ok(ClosedPlans::default()),
        };
        Ok(ClosedPlans {
            allocated: Some(allocated),
            ..ClosedPlans::default()
        })
    }

    /// A literal whose matcher reads its `lastIndex` starts a new object of 0 (`regexp_edges`).
    fn regexp_plan(&mut self, site: u32) -> Result<ClosedPlans, String> {
        self.regexp_evaluated(site)?;
        Ok(ClosedPlans::default())
    }

    /// The object literal at `pc`: its fields' values, each written as its key's field, the defaults a callee
    /// overwrites first left out.
    fn object_literal(
        &mut self,
        pc: usize,
        state: &[Val],
        instruction: WideInstruction,
    ) -> Result<ir::Value, String> {
        let (allocated, class) = self.object_class_at(pc)?;
        let (site, values) = heap::object_literal(instruction).ok_or("no object literal")?;
        let atoms = self
            .module
            .program
            .object_site_atoms(site)
            .ok_or("an object literal of no shape")?;
        let overwritten = |atom: &u32| {
            self.module
                .analysis
                .bodies
                .overwritten(self.index, site, *atom)
        };
        let live: Vec<(u32, u16)> = atoms
            .iter()
            .zip(values)
            .filter(|(atom, _)| !overwritten(atom))
            .map(|(atom, register)| (*atom, register))
            .collect();
        for (atom, register) in live {
            self.literal_field(state, allocated, class, atom, register)?;
        }
        Ok(allocated)
    }

    /// A concatenation's pieces: each part's value captured as its piece, as a `+`'s operands are
    /// (`Emitter::concat_plan`).
    fn concat_pieces_plan(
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

    /// The plan of a row that writes one element of an array literal: a push onto a growing literal's record, or
    /// the element's sealed place and the value it is widened to.
    fn element_write_plan(
        &mut self,
        state: &[Val],
        instruction: WideInstruction,
    ) -> Result<ClosedPlans, String> {
        let Val::Array(function, at) = kinds::register(state, instruction.register_b())? else {
            return Err("an element of no array".into());
        };
        // A growing literal's elements are pushed in order onto its record (`heap::define_element`).
        if self.module.analysis.facts.grown((function, at)).is_some() {
            self.push_register(
                state,
                (function, at),
                instruction.register_b(),
                instruction.register_a(),
            )?;
            return Ok(ClosedPlans::default());
        }
        let (offset, element) = self.element_at((function, at), instruction.imm() as usize)?;
        let kind = kinds::register(state, instruction.register_a())?;
        // An element the build holds whole has no word to write (`element_plan` reads it as no load).
        if element.whole() {
            return Ok(ClosedPlans::default());
        }
        let widen = element_write_widen(&kind, &element)?;
        let kept = self
            .element_key((function, at), instruction.imm() as usize, &element)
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
        let place = property_place(offset, &field, atom)?;
        let kind = kinds::register(state, register)?;
        let held = match kind {
            Val::Null => Held::Pointer(code::constant(self.b, self.module.pointer, 0)),
            _ => self.read(usize::from(register), &kind),
        };
        let held = self.conform(held, &kind, &field)?;
        let word = match (held, field.held_rank()) {
            (Held::Number(value, from), Some(rank)) => self.widen(value, from, rank),
            (Held::Pointer(value), None) if field.is_pointer() => value,
            (Held::Boolean(byte), None) if field == Val::Boolean => byte,
            _ => return Err(format!("a literal's {kind:?} in a field of {field:?}")),
        };
        closed::field_write(self.b, allocated, place, word);
        Ok(())
    }

    /// The variable an element of the array literal at `site` stays in, where this function builds
    /// the literal at most once per entry: residual arrays are never written after their
    /// definitions, so a read of the element is the value defined (Static binding), no load.
    pub(super) fn element_key(&self, site: (u32, u32), index: usize, element: &Val) -> Option<Key> {
        let rank = element
            .held_rank()
            .or_else(|| element.is_pointer().then_some(lower::POINTER_ELEMENT))?;
        (site.0 == self.index
            && self.built_once(site.1 as usize)
            && !self.module.analysis.facts.stored(site))
        .then_some(Key::Element(site.1, index, rank))
    }
}

/// Whether an element write of `kind` into an array of `element` widens it: an int32 does (`closed::widened`).
fn element_write_widen(kind: &Val, element: &Val) -> Result<bool, String> {
    Ok(match (kind.held_rank(), element.held_rank()) {
        (Some(from), Some(to)) if from == to => false,
        // An int32 widens to the element's word (`closed::widened`).
        (Some(RANK_INT32), Some(_)) => true,
        (None, None) if kind.is_pointer() && element.is_pointer() => false,
        _ => return Err(format!("an element of {kind:?} in an array of {element:?}")),
    })
}
