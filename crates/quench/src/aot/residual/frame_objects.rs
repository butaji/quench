//! Constructions whose object can live in their function's frame: no register that may hold it lets it reach anything
//! else, and none still holds it when the construction runs again. Per site, a forward may-analysis from the
//! construction tracks the registers that may hold its latest object (`fresh`) or an earlier one (`stale`): a copy
//! makes its destination a holder of what its source holds, any other write ends a holding, and a holder may only be
//! copied, read a named field of, have a named field stored to (of a value no holder holds), or be passed where the
//! callee confines it (`param_escape`): the callee's frame lies within this one's. A stale holder may not be read at
//! all, since the frame keeps one object per site, which the next construction overwrites. The object is then
//! reachable only through the frame while its function runs (allocation sinking: Kotzmann and Mössenböck, VEE 2005;
//! argument escape: Choi et al., OOPSLA 1999), and Cranelift forwards its fields from the stores to the reads.
//!
//! The same walk follows a function's own parameter or `this` (`Origin`), which is how `param_escape` proves a callee
//! confines one.
use quench_layers::engine::closed_code::ir;
use quench_runtime::bytecode::{
    FieldLookup, Register, Traits, WideInstruction, for_each_instruction_successor, unfold,
};
use quench_runtime::staged::meaning_residual::{
    is_get_field_opcode, is_move_opcode, is_set_field_opcode,
};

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

/// Where the holders a walk follows come from: a construction site's object, a function's `this` (each `LoadThis`
/// result), or the value its parameter's home register holds at entry.
#[derive(Clone, Copy)]
pub(super) enum Origin {
    Site(usize),
    This,
    Parameter(Register),
}

/// How a walk asks whether the call at a pc confines the holders of `fresh` it passes (`param_escape::call_confines`).
pub(super) type Calls<'c> = &'c dyn Fn(usize, WideInstruction, &[Register]) -> bool;

/// Whether no holder of `origin`'s object in `code` lets it out (module docs).
pub(super) fn confines(code: &[WideInstruction], origin: Origin, calls: Calls<'_>) -> bool {
    let start = match origin {
        Origin::Site(site) => site,
        Origin::This | Origin::Parameter(_) => 0,
    };
    if start >= code.len() {
        return true;
    }
    let mut entered: Vec<Option<Holders>> = vec![None; code.len()];
    entered[start] = Some(Holders {
        fresh: match origin {
            Origin::Parameter(home) => vec![home],
            _ => Vec::new(),
        },
        stale: Vec::new(),
    });
    let mut work = vec![start];
    while let Some(pc) = work.pop() {
        let held = entered[pc].clone().unwrap_or_default();
        let Some(after) = step((code[pc], pc), origin, held, calls) else {
            return false;
        };
        for_each_instruction_successor(pc, code[pc], |target| {
            if let Some(entry) = entered.get_mut(target) {
                let joined = entry
                    .as_ref()
                    .map_or_else(|| after.clone(), |entry| entry.joined(&after));
                if entry.as_ref() != Some(&joined) {
                    *entry = Some(joined);
                    work.push(target);
                }
            }
        });
    }
    true
}

/// The holders after `instruction` at `pc`, or `None` where it lets a holder's object escape or reads a stale holder.
fn step(
    (instruction, pc): (WideInstruction, usize),
    origin: Origin,
    mut held: Holders,
    calls: Calls<'_>,
) -> Option<Holders> {
    // An instruction that returns its result reads what its plain form reads.
    let (plain, returns) = instruction.split_return();
    let reads = unfold::read_registers(plain).ok()?;
    if reads.iter().any(|register| held.stale.contains(register)) {
        return None;
    }
    let touches = reads.iter().any(|register| held.fresh.contains(register));
    if touches && !confined(plain, &held.fresh) && !calls(pc, plain, &held.fresh) {
        return None;
    }
    let copies = is_move_opcode(plain) && held.fresh.contains(&plain.register_b());
    for written in instruction.written_registers() {
        held.forget(written);
    }
    let at_site = matches!(origin, Origin::Site(site) if site == pc);
    if at_site {
        held.stale.append(&mut held.fresh);
    }
    let makes = at_site || matches!(origin, Origin::This) && instruction.op().traits().has(Traits::THIS_LEAF);
    if makes || copies {
        // A holder an instruction returns as it computes leaves the frame.
        if returns {
            return None;
        }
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
    is_set_field_opcode(instruction)
        && held(instruction.register_b())
        && !held(instruction.register_a())
}

impl super::emit::Emitter<'_, '_> {
    /// The object a construction at `pc` of `class` makes, tagged: in the frame where it stays there (`confines`)
    /// and its constructor, run unbound (`own`), does nothing but store fields; its words the tag or the constructor
    /// writes first are left as the cell holds them (`stored_first`).
    pub(super) fn constructed(
        &mut self,
        pc: usize,
        class: u32,
        (constructor, own): (u32, bool),
    ) -> ir::Value {
        let stored = self.stored_words(class, constructor);
        let tagged = self.tagged(class);
        let written = |word| tagged(word) || stored.contains(&word);
        let bytes = self.module.analysis.object_bytes(class);
        let object = if own && self.in_frame(pc, constructor) {
            let object = self.frame_object(bytes);
            self.zero_unwritten(object, bytes.div_ceil(super::heap::FIELD_BYTES), written);
            object
        } else {
            self.allocate(pc, bytes, written)
        };
        self.tag(object, class);
        object
    }

    /// Whether the construction at `pc`, run by `constructor`, keeps its object in the frame: the constructor only
    /// stores fields, the function catches nothing (whose handlers' edges the walk does not take), and no holder lets
    /// the object out (`confines`).
    fn in_frame(&self, pc: usize, constructor: u32) -> bool {
        let bodies = &self.module.analysis.bodies;
        let catches = !self
            .module
            .program
            .function(bodies.origin(self.index))
            .handlers
            .is_empty();
        !catches
            && super::stored_first::entry(bodies.code(constructor)).only_stores
            && confines(
                bodies.code(self.index),
                Origin::Site(pc),
                &|at, instruction, fresh| {
                    super::param_escape::call_confines(
                        (self.module.analysis, &self.module.confined),
                        (self.index, at),
                        instruction,
                        fresh,
                    )
                },
            )
    }
}
