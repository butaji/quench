//! Constructions whose object can live in their function's frame: no register that may hold it lets it reach anything
//! else, and none still holds it when the construction runs again. Per site, a forward may-analysis from the
//! construction tracks the registers that may hold its latest object (`fresh`) or an earlier one (`stale`): a copy
//! makes its destination a holder of what its source holds, any other write ends a holding, and a holder may only be
//! copied, read a named field of, or have a named field stored to (of a value no holder holds). A stale holder may not
//! be read at all, since the frame keeps one object per site, which the next construction overwrites. The object is
//! then reachable only through the frame while its function runs (allocation sinking: Kotzmann and Mössenböck, VEE
//! 2005), and Cranelift forwards its fields from the stores to the reads.
use quench_runtime::bytecode::{for_each_instruction_successor, unfold, FieldLookup, Register, WideInstruction};
use quench_layers::engine::closed_code::ir;
use quench_runtime::staged::sealed;
use quench_runtime::staged::meaning_residual::{is_get_field_opcode, is_move_opcode, is_set_field_opcode};

/// The registers that may hold the site's object at a pc.
#[derive(Clone, Default, PartialEq)]
struct Holders {
    fresh: Vec<Register>,
    stale: Vec<Register>,
}

impl Holders {
    fn joined(&self, other: &Self) -> Self {
        let union = |a: &[Register], b: &[Register]| {
            let mut all: Vec<Register> = a.iter().chain(b).copied().collect();
            all.sort_unstable();
            all.dedup();
            all
        };
        Self {
            fresh: union(&self.fresh, &other.fresh),
            stale: union(&self.stale, &other.stale),
        }
    }

    /// Ends every holding of `register`.
    fn forget(&mut self, register: Register) {
        self.fresh.retain(|held| *held != register);
        self.stale.retain(|held| *held != register);
    }
}

/// Whether the object the construction at `site` of `code` makes can live in the frame (module docs).
pub(super) fn stays_in_frame(code: &[WideInstruction], site: usize) -> bool {
    let mut entered: Vec<Option<Holders>> = vec![None; code.len()];
    entered[site] = Some(Holders::default());
    let mut work = vec![site];
    while let Some(pc) = work.pop() {
        let held = entered[pc].clone().unwrap_or_default();
        let Some(after) = step(code[pc], pc == site, held) else {
            return false;
        };
        for_each_instruction_successor(pc, code[pc], |target| {
            if let Some(entry) = entered.get_mut(target) {
                let joined = entry.as_ref().map_or_else(|| after.clone(), |entry| entry.joined(&after));
                if entry.as_ref() != Some(&joined) {
                    *entry = Some(joined);
                    work.push(target);
                }
            }
        });
    }
    true
}

/// The holders after `instruction` (the site's construction where `at_site`), or `None` where it lets a holder's
/// object escape or reads a stale holder.
fn step(instruction: WideInstruction, at_site: bool, mut held: Holders) -> Option<Holders> {
    let reads = unfold::read_registers(instruction).ok()?;
    if reads.iter().any(|register| held.stale.contains(register)) {
        return None;
    }
    let touches = reads.iter().any(|register| held.fresh.contains(register));
    if touches && !confined(instruction, &held.fresh) {
        return None;
    }
    let copies = is_move_opcode(instruction) && held.fresh.contains(&instruction.register_b());
    for written in instruction.written_registers() {
        held.forget(written);
    }
    if at_site {
        held.stale.append(&mut held.fresh);
    }
    if at_site || copies {
        held.fresh.push(instruction.result_register());
    }
    Some(held)
}

/// Whether `instruction`, which reads a holder of `fresh`, keeps its object to the frame: a copy, a named read through
/// it, or a named store to it of a value no holder holds.
fn confined(instruction: WideInstruction, fresh: &[Register]) -> bool {
    let held = |register: Register| fresh.contains(&register);
    if is_move_opcode(instruction) {
        return true;
    }
    if is_get_field_opcode(instruction) {
        return matches!(instruction.field_lookup(), Some(FieldLookup::Atom { base, .. })
            if base.register_index().is_some_and(held));
    }
    is_set_field_opcode(instruction) && held(instruction.register_b()) && !held(instruction.register_a())
}

impl super::emit::Emitter<'_, '_> {
    /// The object a construction at `pc` of `class` makes, tagged: in the frame where it stays there (`stays_in_frame`)
    /// and its constructor, run unbound (`own`), does nothing but store fields; its words the tag or the constructor
    /// writes first are left as the cell holds them (`stored_first`).
    pub(super) fn constructed(&mut self, pc: usize, class: u32, (constructor, own): (u32, bool)) -> ir::Value {
        let stored = self.stored_words(class, constructor);
        let tagged = self.tagged(class);
        let written = |word| tagged(word) || stored.contains(&word);
        let bytes = self.module.analysis.object_bytes(class);
        let object = if own && self.in_frame(pc, constructor) {
            let object = self.frame_object(bytes, self.holds_words(class));
            self.zero_unwritten(object, bytes.div_ceil(super::heap::FIELD_BYTES), written);
            object
        } else {
            self.allocate(pc, bytes, written)
        };
        self.tag(object, class);
        object
    }

    /// Whether an object of `class` may hold a pointer, which the marking must read in the frame: a field held as a word
    /// (an object, a string, a closure) rather than a number or a boolean.
    fn holds_words(&self, class: u32) -> bool {
        let analysis = &self.module.analysis;
        let fields = analysis.facts.classes.get(class as usize).into_iter().flatten().enumerate();
        fields.into_iter().any(|(index, (_, kind))| {
            super::object_emit::place(analysis.field_offset(class, index), kind)
                .map_or(true, |place| place.held == sealed::Held::Word)
        })
    }

    /// Whether the construction at `pc`, run by `constructor`, keeps its object in the frame: the constructor only
    /// stores fields, the function catches nothing (whose handlers' edges the walk does not take), and no holder lets
    /// the object out (`stays_in_frame`).
    fn in_frame(&self, pc: usize, constructor: u32) -> bool {
        let bodies = &self.module.analysis.bodies;
        let catches = !self.module.program.function(bodies.origin(self.index)).handlers.is_empty();
        !catches
            && super::stored_first::entry(bodies.code(constructor)).only_stores
            && stays_in_frame(bodies.code(self.index), pc)
    }
}
