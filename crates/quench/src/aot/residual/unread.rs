//! Fields the closed program never reads. A class's field that no reached named read takes holds nothing anyone
//! observes: its kind becomes `undefined`, a value the build holds whole, so every store to it folds (`field_store`)
//! and the value a store would convert (a concatenation's string, a checked int32) is never built. C keeps no
//! write-only member either.
//!
//! A read is a reached named read (the residual's one field read, `ops::field`) of an object of the class, or of an
//! union of classes (a read of each), or of a value of no known kind (a read of its atom of every class). Only the
//! field's kind changes, never the layout, so a union's places stay where `union::align_fields` put them. A class whose
//! objects serve as another class's prototype, or that a literal builds, keeps every field: a prototype chain reads a
//! field of a class the base's kind does not name, and a literal writes its keys at its row.
use super::heap::Facts;
use super::kinds::{Analysis, Val};
use quench_runtime::ResidualProgram;
use quench_runtime::bytecode::unfold::parameter_homes;
use quench_runtime::bytecode::{FieldLookup, Register, Traits};
use quench_runtime::compile::aot_facts::may_read;
use quench_runtime::staged::meaning_residual::is_get_field_opcode;

/// What the reached named reads take: the (class, atom) pairs, and the atoms read of an object of no known class.
#[derive(Default)]
struct Reads {
    pairs: Vec<(u32, u32)>,
    wide: Vec<u32>,
}

impl Reads {
    /// Notes a read of `atom` from `base`. Only an object of a class, a union of classes or a value of no known kind
    /// (`Top`) may hold a class's fields: a closure's, `Math`'s or an array's fields are their own records'.
    fn note(&mut self, base: &Val, atom: u32) {
        match base {
            Val::Union(classes, _) => self
                .pairs
                .extend(classes.get().iter().map(|class| (*class, atom))),
            Val::Top => self.wide.push(atom),
            base => self.pairs.extend(base.class().map(|class| (class, atom))),
        }
    }

    fn reads(&self, class: u32, atom: u32) -> bool {
        self.wide.contains(&atom) || self.pairs.contains(&(class, atom))
    }
}

/// Folds each field of `analysis` no reached read takes to `undefined`.
pub(super) fn fold_unread(program: &ResidualProgram, analysis: &mut Analysis) {
    let reads = reads(analysis);
    let facts = &mut analysis.facts;
    for class in 0..facts.classes.len() as u32 {
        if facts.prototype_objects.contains(&class) || analysis.bodies.literal_site(class).is_some()
        {
            continue;
        }
        let defaults = facts
            .defaults
            .get(analysis.bodies.origin(class))
            .cloned()
            .unwrap_or_default();
        for (atom, kind) in &mut facts.classes[class as usize] {
            if !reads.reads(class, *atom) && !defaults.contains(atom) {
                *kind = Val::Undefined;
            }
        }
    }
    fold_unread_params(program, analysis);
}

/// Folds to `undefined` each parameter whose value only stores to folded fields read: the value is never observed,
/// so no call passes it (`passed_arguments` passes no word for a value the build holds whole) and no caller builds it.
/// A parameter is its home register (`unfold::parameter_homes`), from entry until the code writes it; one with no home
/// (a local its closures capture, `kinds::unhomed`) or that the code writes keeps its kind, as does each parameter of a
/// function that reads `arguments`.
fn fold_unread_params(program: &ResidualProgram, analysis: &mut Analysis) {
    for function in 0..analysis.functions.len() {
        let index = function as u32;
        if index == analysis.entry || analysis.bodies.reads_arguments(index) {
            continue;
        }
        let origin = program.function(analysis.bodies.origin(index));
        let unread: Vec<u16> = parameter_homes(origin)
            .into_iter()
            .filter(|(_, home)| only_folded_stores(analysis, index, *home))
            .map(|(argument, _)| argument)
            .collect();
        if let Some(kinds) = &mut analysis.functions[function] {
            for argument in unread {
                if let Some(param) = kinds.params.get_mut(usize::from(argument)) {
                    *param = Val::Undefined;
                }
            }
        }
    }
}

/// Whether the code of `function` never writes `register` and reads it only as the value a reached named store
/// writes to a field folded to `undefined`.
fn only_folded_stores(analysis: &Analysis, function: u32, register: Register) -> bool {
    let Some(kinds) = &analysis.functions[function as usize] else {
        return false;
    };
    analysis
        .bodies
        .code(function)
        .iter()
        .enumerate()
        .all(|(pc, instruction)| {
            if instruction
                .written_registers()
                .any(|written| written == register)
            {
                return false;
            }
            if !kinds.states.reached(pc) || !may_read(*instruction, register) {
                return true;
            }
            if !instruction.op().traits().has(Traits::OWN_FIELD_WRITE)
                || instruction.register_a() != register
            {
                return false;
            }
            let base = super::heap::written_object(*instruction);
            let target = match base {
                Some(base) => kinds.states.slot(pc, usize::from(base)).cloned(),
                None => Some(kinds.this),
            };
            base != Some(register)
                && target.is_some_and(|target| {
                    folded(&analysis.facts, &target, instruction.atom_index())
                })
        })
}

/// Whether field `atom` of every class `object` may be holds `undefined` alone (`fold_unread`).
fn folded(facts: &Facts, object: &Val, atom: u32) -> bool {
    let classes: Vec<u32> = match object {
        Val::Union(classes, _) => classes.get().to_vec(),
        object => object.class().into_iter().collect(),
    };
    !classes.is_empty()
        && classes
            .iter()
            .all(|class| matches!(facts.field(*class, atom), Some((_, Val::Undefined))))
}

/// Every reached named read of `analysis`'s functions.
fn reads(analysis: &Analysis) -> Reads {
    let mut reads = Reads::default();
    for (function, kinds) in analysis.functions.iter().enumerate() {
        let Some(kinds) = kinds else { continue };
        let registers = analysis.bodies.registers(function as u32);
        for (pc, instruction) in analysis.bodies.code(function as u32).iter().enumerate() {
            let Some(FieldLookup::Atom { atom, base, .. }) = is_get_field_opcode(*instruction)
                .then(|| instruction.field_lookup())
                .flatten()
            else {
                continue;
            };
            let Some(state) = kinds.states.get(pc) else {
                continue;
            };
            match read_base((&kinds.this, registers), &state, base) {
                Ok(object) => reads.note(&object, atom),
                Err(_) => reads.wide.push(atom),
            }
        }
    }
    reads
}

/// The object a named field read takes, in the frame `state` of a function with `this` and `registers` registers: a
/// register, `this`, or a local the lookup fused (past the registers).
pub(super) fn read_base(
    (this, registers): (&Val, usize),
    state: &[Val],
    base: quench_runtime::bytecode::FieldBase,
) -> Result<Val, String> {
    match base.register_index() {
        Some(register) => super::kinds::register(state, register),
        None if base == quench_runtime::bytecode::FieldBase::THIS => Ok(*this),
        None => match base.local_index() {
            Some(slot) => state
                .get(registers + usize::from(slot))
                .cloned()
                .ok_or_else(|| "a local past the frame".into()),
            None => Err("a field of no register".into()),
        },
    }
}
