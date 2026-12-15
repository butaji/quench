//! Resolve binding owners from function headers. Read local initialization
//! only for functions in the lexical ancestry of a reached body.

use super::Binding;
use crate::ResidualProgram;
use crate::bytecode::{Atom, RootSlotRule};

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
    /// The scopes of `program`: each function's parent, the root slots' projections, and how each
    /// name the script declares starts.
    #[cold]
    pub fn of(program: &ResidualProgram) -> Self {
        let parents = program
            .functions
            .iter()
            .map(|slot| slot.header().parent)
            .collect();
        let prepared = vec![None; program.functions.len()];
        let Some(root) = program.functions.first().map(|_| program.function(0)) else {
            return Self::default();
        };
        let root_rules = (0..root.local_atoms.len())
            .map(|slot| program.root_slot_rule(slot))
            .collect();
        let mut initial = vec![Initial::Host; program.atoms.len()];
        let declared = [
            (root.global_var_atoms(), Initial::Undefined),
            (root.global_lexical_atoms(), Initial::Nothing),
            (root.global_function_atoms(), Initial::Nothing),
        ];
        for (atoms, start) in declared {
            for &atom in atoms {
                initial[atom as usize] = start;
            }
        }
        Self {
            parents,
            prepared,
            root_rules,
            lexical: root.global_lexical_atoms().to_vec(),
            initial,
        }
    }

    /// A prepared scope implies its entire parent chain is ready. An entry
    /// can begin inside a nested function without running its parents.
    #[cold]
    pub(super) fn prepare(&mut self, program: &ResidualProgram, mut index: usize, external: bool) {
        while self.prepared[index].is_none() {
            let function = program.function(index);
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
