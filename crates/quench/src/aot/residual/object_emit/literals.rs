//! Literal rows in a residual function (`object_emit`): objects of keys and of their class, the literal's plan
//! as the closed program takes it (`ClosedPlans`), and the element a definition of an array literal writes.
use super::*;

impl Emitter<'_, '_> {
    /// The empty object the literal or construction at `pc` builds: an object of its site's class
    /// (`Bodies::literal_class`), allocated as a construction's is; its definitions then write its fields' places.
    pub(in crate::aot::residual) fn object_at(&mut self, pc: usize) -> Result<ir::Value, String> {
        let class = self
            .module
            .analysis
            .bodies
            .literal_class(self.index, pc)
            .ok_or("an object literal at no site")?;
        let allocated = self.allocate(
            pc,
            self.module.analysis.object_bytes(class),
            self.tagged_words(class),
        );
        self.tag(allocated, class);
        Ok(allocated)
    }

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
            Some((_, allocation)) => self.allocated_plan(pc, state, instruction, allocation),
            None => self.element_definition_plan(state, instruction),
        }
    }

    /// The plan of a row that allocates: the object, array or closure its allocation makes, which its definitions
    /// fill (`allocated`); a concatenation is held as its pieces; any other allocation plans nothing.
    fn allocated_plan(
        &mut self,
        pc: usize,
        state: &[Val],
        instruction: WideInstruction,
        allocation: Allocation,
    ) -> Result<ClosedPlans, String> {
        let allocated = match allocation {
            // A growing array is its record (length, values' address, capacity), empty: the push edge grows it.
            Allocation::Array { length, .. } => self.array_at(pc, length as usize),
            // An empty object literal is an object of its site's class (`Bodies::literal_class`).
            Allocation::Empty => self.object_at(pc)?,
            Allocation::ObjectPair { .. } | Allocation::ObjectLiteral { .. } => {
                return self.object_literal_plan(pc, state, instruction);
            }
            // A constant array is its site's words, each element written as the program constant it holds.
            Allocation::ConstArray { constant, count } => {
                self.constant_array(pc, constant, count)?
            }
            // A bound closure is its maker's record (`Facts::bound`): this function's.
            Allocation::Closure { function } if self.module.analysis.facts.bound(function) => {
                self.record_of(self.index)
            }
            Allocation::Concat { window } => return self.window_concat_plan(pc, state, window),
            _ => return Ok(ClosedPlans::default()),
        };
        Ok(ClosedPlans {
            allocated: Some(allocated),
            ..ClosedPlans::default()
        })
    }

    /// The plan of an object literal of keys: an object of its site's class (`Bodies::literal_class`), allocated as a
    /// construction's is; each key's value is written to its field's place as a store would write it, but a default a
    /// callee overwrites first (`Bodies::overwritten`) takes no write.
    fn object_literal_plan(
        &mut self,
        pc: usize,
        state: &[Val],
        instruction: WideInstruction,
    ) -> Result<ClosedPlans, String> {
        let class = self
            .module
            .analysis
            .bodies
            .literal_class(self.index, pc)
            .ok_or("an object literal at no site")?;
        let allocated = self.allocate(
            pc,
            self.module.analysis.object_bytes(class),
            self.tagged_words(class),
        );
        self.tag(allocated, class);
        for (atom, register) in self.live_literal_keys(instruction)? {
            self.literal_field(state, allocated, class, atom, register)?;
        }
        Ok(ClosedPlans {
            allocated: Some(allocated),
            ..ClosedPlans::default()
        })
    }

    /// The keys of an object literal the build writes, each with its register: a default a callee overwrites first
    /// (`Bodies::overwritten`) is no write.
    fn live_literal_keys(&self, instruction: WideInstruction) -> Result<Vec<(u32, u16)>, String> {
        let (site, values) =
            super::super::heap::object_literal(instruction).ok_or("no object literal")?;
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
        Ok(atoms
            .iter()
            .zip(values)
            .filter(|(atom, _)| !overwritten(atom))
            .map(|(atom, register)| (*atom, register))
            .collect())
    }

    /// The plan of a concatenation the build holds as Static pieces (`Val::Concat`): each part's value captured as its
    /// piece, as a `+`'s operands are (`Emitter::concat_plan`).
    fn window_concat_plan(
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

    /// The plan of a row that defines an element of an array literal: the element's sealed place, whether its int32
    /// widens, and the variable it stays in where the build fixes it (`element_key`).
    fn element_definition_plan(
        &mut self,
        state: &[Val],
        instruction: WideInstruction,
    ) -> Result<ClosedPlans, String> {
        let Val::Array(function, at) = kinds::register(state, instruction.register_b())? else {
            return Err("an element of no array".into());
        };
        let (offset, element) = self.element_at((function, at), instruction.imm() as usize)?;
        let kind = kinds::register(state, instruction.register_a())?;
        let widen = match (kind.held_rank(), element.held_rank()) {
            (Some(from), Some(to)) if from == to => false,
            // An int32 widens to the element's word (`closed::widened`).
            (Some(RANK_INT32), Some(_)) => true,
            (None, None) if kind.is_pointer() && element.is_pointer() => false,
            _ => return Err(format!("an element of {kind:?} in an array of {element:?}")),
        };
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
            (Held::Boolean(byte), None) if field == Val::Boolean => byte,
            _ => return Err(format!("a literal's {kind:?} in a field of {field:?}")),
        };
        closed::field_write(self.b, allocated, place, word);
        Ok(())
    }
}
