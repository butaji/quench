//! Resolve binding owners from function headers. Read local initialization
//! only for functions in the lexical ancestry of a reached body.

use super::Binding;
use crate::bytecode::{Atom, RootSlotRule};
use crate::staged::program_set::ProgramSet;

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
    dead_zones: crate::bitset::BitSet,
    parameters: u16,
    unknown_arguments: bool,
}

/// The program's scope structure, as the solve resolves accesses by it.
#[derive(Default)]
pub struct Scopes {
    parents: Vec<Option<u32>>,
    prepared: Vec<Option<Scope>>,
    root_rules: Vec<RootSlotRule>,
    pub(super) lexical: Vec<Atom>,
    /// How each atom's global starts, by atom.
    initial: Vec<Initial>,
}

impl Scopes {
    /// The scopes of `set`: each function's parent, the root slots' projections, and how each
    /// name the script declares starts. The root is the set's function 0.
    #[cold]
    pub fn of(set: &ProgramSet<'_>) -> Self {
        let count = set.function_count();
        if count == 0 {
            return Self::default();
        }
        let parents = (0..count as u32)
            .map(|global| set.header(global).parent.map(|parent| set.sibling(global, parent)))
            .collect();
        let prepared = vec![None; count];
        let root = set.record(0);
        let root_rules = (0..root.local_atoms.len())
            .map(|slot| set.entry().root_slot_rule(slot))
            .collect();
        let mut initial = vec![Initial::Host; set.names().len()];
        let declared = [
            (root.global_var_atoms(), Initial::Undefined),
            (root.global_lexical_atoms(), Initial::Nothing),
            (root.global_function_atoms(), Initial::Nothing),
        ];
        for (atoms, start) in declared {
            for &atom in atoms {
                initial[set.atom(0, atom) as usize] = start;
            }
        }
        Self {
            parents,
            prepared,
            root_rules,
            lexical: root.global_lexical_atoms().iter().map(|&atom| set.atom(0, atom)).collect(),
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
            self.prepared[index] = Some(Scope {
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

    /// The binding of `slot` in the environment of `owner`: a root slot's projection where the
    /// declaration makes it a global.
    pub(super) fn slot(&self, owner: u32, slot: u16) -> Binding {
        let rule = self
            .parents
            .get(owner as usize)
            .copied()
            .flatten()
            .map_or_else(|| self.root_rules.get(usize::from(slot)).copied(), |_| None);
        match rule {
            Some(RootSlotRule::GlobalVar(atom) | RootSlotRule::GlobalLexical(atom)) => {
                Binding::Name(atom)
            }
            _ => Binding::Slot { owner, slot },
        }
    }

    /// The binding a capture of `slot`, `depth` scopes out of `function`, reads.
    pub(super) fn capture(&self, function: u32, depth: u16) -> Option<u32> {
        (0..=depth).try_fold(function, |at, _| {
            self.parents.get(at as usize).copied().flatten()
        })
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
                if scope.dead_zones.contains(usize::from(slot)) {
                    Initial::Nothing
                } else {
                    Initial::Undefined
                }
            }
            Binding::Name(atom) => self
                .initial
                .get(atom as usize)
                .copied()
                .unwrap_or(Initial::Host),
        }
    }
}
