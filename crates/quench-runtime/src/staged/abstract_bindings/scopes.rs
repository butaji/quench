//! Resolve binding owners from function headers. Read local initialization
//! only for functions in the lexical ancestry of a reached body.

use super::Binding;
use crate::bytecode::{Atom, Function, RootSlotRule};
use crate::staged::program_set::ProgramSet;
use rustc_hash::FxHashSet;

/// What holds a binding before the program's first store to it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Initial {
    /// A hoisted function or a binding in its dead zone: no read precedes the first store.
    Nothing,
    /// The call row binds every parameter before executing the body,
    /// including explicit undefined values for omitted arguments.
    Parameter,
    /// A `var` or an environment slot: `undefined` until stored.
    Undefined,
    /// The host's global or a parameter with an unknown incoming value.
    Host,
}

#[derive(Clone)]
struct Scope {
    declarations: usize,
    dead_zones: crate::bitset::BitSet,
    parameters: u16,
    unknown_arguments: bool,
}

/// Each global name `root`, the root of file `file`, declares starts as its declaration makes it.
fn declare(set: &ProgramSet<'_>, file: usize, root: &Function, initial: &mut [Initial]) {
    let declared = [
        (root.global_var_atoms(), Initial::Undefined),
        (root.global_lexical_atoms(), Initial::Nothing),
        (root.global_function_atoms(), Initial::Nothing),
    ];
    for (atoms, start) in declared {
        for &atom in atoms {
            initial[set.atom(file, atom.raw()).index()] = start;
        }
    }
}

/// What a parentless function's slot is: its root slot rule (from its own file), and for a module's import slot,
/// the exporter's cell it reads, as (exporter's root global, exporter's slot).
#[derive(Clone, Copy)]
struct RootSlot {
    rule: RootSlotRule,
    cell: Option<(u32, u16)>,
}

/// The exporter cell of slot `slot` of local function `local` of file `file`, where the slot imports one. Only a
/// module's root holds import slots, so every other function keeps its own cells.
fn import_cell(set: &ProgramSet<'_>, file: usize, local: u32, slot: usize) -> Option<(u32, u16)> {
    if local != 0 {
        return None;
    }
    let slot = u16::try_from(slot).ok()?;
    let (exporter, exported) = set.links().cell(file as u32, slot);
    let exporter_root = set.global(exporter as usize, 0);
    ((exporter, exported) != (file as u32, slot)).then_some((exporter_root, exported))
}

/// Per function, the slots it holds where it is parentless: each slot's root slot rule and import cell, from the
/// function's own file.
fn root_slots(set: &ProgramSet<'_>, parents: &[Option<u32>]) -> Vec<Vec<RootSlot>> {
    (0..parents.len() as u32)
        .map(|global| {
            if parents[global as usize].is_some() {
                return Vec::new();
            }
            let (program, local) = set.function(global);
            let file = set.file(global);
            (0..set.record(global).local_atoms.len())
                .map(|slot| RootSlot {
                    rule: match program.root_slot_rule(slot) {
                        RootSlotRule::GlobalVar(atom) => RootSlotRule::GlobalVar(set.atom(file, atom.raw())),
                        RootSlotRule::GlobalLexical(atom) => RootSlotRule::GlobalLexical(set.atom(file, atom.raw())),
                        rule @ (RootSlotRule::Import | RootSlotRule::Binding) => rule,
                    },
                    cell: import_cell(set, file, local, slot),
                })
                .collect()
        })
        .collect()
}

/// The program's scope structure, as the solve resolves accesses by it.
#[derive(Default)]
pub struct Scopes {
    parents: Vec<Option<u32>>,
    prepared: Vec<Option<Scope>>,
    /// Per function, each of its slots where it is parentless (a root), `RootSlot`.
    root_slots: Vec<Vec<RootSlot>>,
    /// The exporter cells some module import reads (`RootSlot::cell`). Their start is undefined-joined: an
    /// import may read its exporter before the exporter stores.
    imported: FxHashSet<(u32, u16)>,
    pub(super) lexical: Vec<Atom>,
    /// How each atom's global starts, by atom.
    initial: Vec<Initial>,
}

impl Scopes {
    /// The scopes of `set`: each function's parent, the root slots' projections, and how each
    /// name the programs declare starts. Every file's function 0 is a root: a module body has its own
    /// environment, so each file declares its own globals (through `ProgramSet::atom`).
    #[cold]
    pub fn of(set: &ProgramSet<'_>) -> Self {
        let count = set.function_count();
        if count == 0 {
            return Self::default();
        }
        let parents: Vec<Option<u32>> = (0..count as u32)
            .map(|global| set.header(global).parent.map(|parent| set.sibling(global, parent)))
            .collect();
        let mut initial = vec![Initial::Host; set.names().len()];
        let mut lexical = Vec::new();
        for (file, _) in set.programs() {
            let root = set.record(set.global(file, 0));
            declare(set, file, root, &mut initial);
            lexical.extend(
                root.global_lexical_atoms()
                    .iter()
                    .map(|&atom| set.atom(file, atom.raw())),
            );
        }
        let root_slots = root_slots(set, &parents);
        let imported: FxHashSet<(u32, u16)> = root_slots.iter().flatten().filter_map(|slot| slot.cell).collect();
        Self {
            root_slots,
            prepared: vec![None; count],
            parents,
            imported,
            lexical,
            initial,
        }
    }

    /// A prepared scope implies its entire parent chain is ready. An entry
    /// can begin inside a nested function without running its parents.
    #[cold]
    pub(super) fn prepare(&mut self, set: &ProgramSet<'_>, mut index: usize, external: bool) {
        while self.prepared[index].is_none() {
            let function = set.record(index as u32);
            let mapped = function.arguments_slot.is_some() && function.arguments_alias_parameters();
            // Along one straight path, every earlier store is definite.
            // Until a closure exposes this activation, even calls cannot
            // write its private slots. A handler could bypass a store.
            let declarations = function.instructions().take_while(|ins| {
                use crate::bytecode::ControlFlowLayout::{Call, Fallthrough};
                function.handlers.is_empty()
                    && !ins.op().makes_closure()
                    && matches!(ins.op().control_flow_layout(), Fallthrough | Call)
            }).count();
            self.prepared[index] = Some(Scope {
                declarations,
                dead_zones: function.dead_zone_slots(),
                parameters: function.local_parameter_count(),
                unknown_arguments: external || mapped,
            });
            let Some(parent) = self.parents[index] else {
                break;
            };
            index = parent as usize;
        }
    }

    pub(super) fn declaration(&self, (owner, pc): (u32, u32)) -> bool {
        self.prepared.get(owner as usize).and_then(Option::as_ref)
            .is_some_and(|scope| (pc as usize) < scope.declarations)
    }

    /// The binding of `slot` in the environment of `owner`: a root slot's projection where the
    /// declaration makes it a global.
    pub(super) fn slot(&self, owner: u32, slot: u16) -> Binding {
        let rule = self
            .root_slots
            .get(owner as usize)
            .and_then(|slots| slots.get(usize::from(slot)))
            .map(|root| root.rule);
        match rule {
            Some(RootSlotRule::GlobalVar(atom) | RootSlotRule::GlobalLexical(atom)) => {
                Binding::Name(atom)
            }
            None | Some(RootSlotRule::Binding | RootSlotRule::Import) => Binding::Slot { owner, slot },
        }
    }

    /// Whether slot `slot` of function `owner` is a module's import binding: a root slot whose cell is its exporter's.
    pub(super) fn import(&self, owner: u32, slot: u16) -> bool {
        self.root_slots
            .get(owner as usize)
            .and_then(|slots| slots.get(usize::from(slot)))
            .is_some_and(|root| root.cell.is_some())
    }

    /// The binding a capture of `slot`, `depth` scopes out of `function`, reads.
    pub(super) fn capture(&self, function: u32, depth: u16) -> Option<Atom> {
        (0..=depth)
            .try_fold(function, |at, _| self.parents.get(at as usize).copied().flatten())
            .map(Atom::from_raw)
    }

    /// How `binding` starts.
    pub(super) fn initial(&self, binding: Binding) -> Initial {
        match binding {
            Binding::Slot { owner, slot } => {
                let Some(scope) = self.prepared.get(owner as usize).and_then(Option::as_ref) else {
                    return Initial::Undefined;
                };
                if slot < scope.parameters {
                    return if scope.unknown_arguments {
                        Initial::Host
                    } else {
                        Initial::Parameter
                    };
                }
                let imported = self.imported.contains(&(owner, slot));
                if scope.dead_zones.contains(usize::from(slot)) && !imported {
                    Initial::Nothing
                } else {
                    Initial::Undefined
                }
            }
            Binding::Name(atom) => self
                .initial
                .get(atom.index())
                .copied()
                .unwrap_or(Initial::Host),
        }
    }
}
