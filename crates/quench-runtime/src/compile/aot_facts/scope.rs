//! What the functions of a program share: each function's parent, the Number constants, and the
//! atoms that name the global object.

use super::value::Key;
use crate::bytecode::{Constant, FieldBase, ResidualProgram, RootSlotRule};
use crate::typed_ir::Type;

/// The root function's id: the program's own code, whose global vars its closures capture.
const ROOT: usize = crate::vm::ROOT_FUNCTION_ID as usize;

/// Names that reach the global object as a value (`globalThis`, and Node's `global`).
const GLOBAL_OBJECT_NAMES: [&str; 2] = ["globalThis", "global"];

/// The program-wide tables the per-function analyses read.
pub(super) struct Scope {
    /// Each function's parent, by function id.
    parents: Vec<Option<u32>>,
    /// Each constant's value where it is a Number, by constant index.
    pub(super) constants: Vec<Option<f64>>,
    /// The atoms that name the global object.
    global_objects: Vec<u32>,
    /// The atom `prototype` interns to, if the program names it.
    pub(super) prototype: Option<u32>,
    /// Each String constant's atom, by constant index.
    pub(super) constant_atoms: Vec<Option<u32>>,
    /// Each `null`, `undefined` or Boolean constant's type, by constant index.
    pub(super) immediates: Vec<Option<Type>>,
    /// Each nested field lookup's last field (`FieldSite`: `base.first.second`, or `base.first`): the field
    /// its read delivers, by site index; `None` for a site with a sink, which stores rather than reads.
    pub(super) site_reads: Vec<Option<u32>>,
    /// Each nested field lookup's base and fields (`base.first.second`), by site index, which a read's
    /// classes follow field by field (`effects::member_type`); `None` for a site with a sink.
    pub(super) site_paths: Vec<Option<(FieldBase, u32, Option<u32>)>>,
    /// Each root slot's global var (`RootSlotRule::GlobalVar`), by slot: a property of the global
    /// object, which the root writes by name and a closure reads through its capture of the slot.
    root_globals: Vec<Option<u32>>,
}

impl Scope {
    pub(super) fn of(program: &ResidualProgram) -> Self {
        Self {
            parents: function_parents(program),
            constants: number_constants(program),
            global_objects: global_object_atoms(program),
            prototype: program
                .atoms
                .iter()
                .position(|name| name == "prototype")
                .map(|atom| atom as u32),
            constant_atoms: string_constant_atoms(program),
            immediates: immediate_types(program),
            site_reads: field_site_reads(program),
            site_paths: field_site_paths(program),
            root_globals: root_global_slots(program),
        }
    }

    /// The binding slot `slot` of `owner`'s environment or frame is: a root slot holding a global
    /// var is that global, however it is reached.
    pub(super) fn binding(&self, owner: u32, slot: u16) -> Key {
        match (owner == ROOT as u32)
            .then(|| self.root_globals.get(usize::from(slot)).copied().flatten())
            .flatten()
        {
            Some(atom) => Key::Global(atom),
            None => Key::Slot { owner, slot },
        }
    }

    pub(super) fn is_global_object(&self, atom: u32) -> bool {
        self.global_objects.contains(&atom)
    }

    /// The function owning the environment `depth` levels out from `function`, which a capture reads.
    pub(super) fn owner(&self, function: u32, depth: u16) -> Option<u32> {
        (0..=depth).try_fold(function, |owner, _| {
            self.parents.get(owner as usize).copied().flatten()
        })
    }
}

fn function_parents(program: &ResidualProgram) -> Vec<Option<u32>> {
    (0..program.function_count())
        .map(|id| program.with_record(id, |function| function.parent))
        .collect()
}

fn number_constants(program: &ResidualProgram) -> Vec<Option<f64>> {
    program
        .constants
        .iter()
        .map(|constant| match constant {
            Constant::Number(value) => Some(*value),
            _ => None,
        })
        .collect()
}

fn global_object_atoms(program: &ResidualProgram) -> Vec<u32> {
    program
        .atoms
        .iter()
        .enumerate()
        .filter(|(_, name)| GLOBAL_OBJECT_NAMES.contains(name))
        .map(|(atom, _)| atom as u32)
        .collect()
}

fn string_constant_atoms(program: &ResidualProgram) -> Vec<Option<u32>> {
    program
        .constants
        .iter()
        .map(|constant| match constant {
            Constant::String(text) => program
                .atoms
                .iter()
                .position(|name| name == text.as_ref())
                .map(|atom| atom as u32),
            _ => None,
        })
        .collect()
}

fn immediate_types(program: &ResidualProgram) -> Vec<Option<Type>> {
    use crate::ValueType;
    program
        .constants
        .iter()
        .map(|constant| match constant {
            Constant::Null => Some(Type::language(ValueType::Null)),
            Constant::Undefined => Some(Type::language(ValueType::Undefined)),
            Constant::Boolean(_) => Some(Type::language(ValueType::Boolean)),
            _ => None,
        })
        .collect()
}

fn field_site_reads(program: &ResidualProgram) -> Vec<Option<u32>> {
    program
        .field_sites
        .iter()
        .map(|site| {
            site.sink
                .is_none()
                .then(|| site.second.map_or(site.first.0, |(atom, _)| atom))
        })
        .collect()
}

fn field_site_paths(program: &ResidualProgram) -> Vec<Option<(FieldBase, u32, Option<u32>)>> {
    program
        .field_sites
        .iter()
        .map(|site| {
            site.sink
                .is_none()
                .then(|| (site.base, site.first.0, site.second.map(|(atom, _)| atom)))
        })
        .collect()
}

fn root_global_slots(program: &ResidualProgram) -> Vec<Option<u32>> {
    (0..program.with_record(ROOT, |root| root.local_atoms.len()))
        .map(|slot| match program.root_slot_rule(slot) {
            RootSlotRule::GlobalVar(atom) => Some(atom),
            _ => None,
        })
        .collect()
}
