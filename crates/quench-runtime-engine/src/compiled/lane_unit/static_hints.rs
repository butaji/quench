//! Static method-name, by-name, local-closure and captured-slot hints, resolved into flat
//! per-PC call targets (`static_call_targets`). A hint is never a proof: replacement and
//! aliasing are handled by call-edge admission, which tries each target a site names behind
//! its own body guard.
#[allow(unused_imports)]
use crate::ext_traits::*;
use quench_runtime::bytecode::{
    Atom, Constant, FieldLookup, Function, PropertyDefinitionMode,
    WideInstruction,
};
use quench_runtime::staged::meaning_facts as facts;

/// The bodies a call site's callee may name statically: a superset of the callees it meets,
/// which the unit's inlining budgets choose among, each behind its own body guard. A name,
/// slot or register defined with more names none.
pub(crate) type StaticTargets = smallvec::SmallVec<[u32; super::super::tier_policy::POLYMORPHISM]>;

#[derive(Clone, Copy)]
enum Definition {
    Closure(u32),
    Name(Atom),
}

/// The distinct bodies stored to one name or slot, every one: a call site narrows them to the
/// targets it guards (`Hints::narrow`).
type Candidates = Vec<u32>;

/// What a program's definitions name: per method atom, per global name and per local slot of
/// every function (flat, by `offsets`), the bodies stored there.
struct Hints {
    methods: Vec<Candidates>,
    named: Vec<Candidates>,
    captured: Vec<Candidates>,
    offsets: Vec<usize>,
    parents: Vec<Option<u32>>,
    /// Each function's declared parameter count.
    params: Vec<u16>,
    /// Each constant's atom when it is a string naming one, projected once.
    constant_names: Vec<Option<Atom>>,
}


/// Every register output retires the previous hypothesis before its new value is recorded.
fn clear_written_hints<T>(hints: &mut [Option<T>], instruction: WideInstruction) {
    for register in instruction.written_registers() {
        hints[usize::from(register)] = None;
    }
}

fn observe(slot: &mut Candidates, target: u32) {
    if !slot.contains(&target) {
        slot.push(target)
    }
}

/// The one body `targets` names, as a definition.
fn single(targets: Option<&Candidates>) -> Option<Definition> {
    match targets.map(|targets| targets.as_slice()) {
        Some(&[target]) => Some(Definition::Closure(target)),
        _ => None,
    }
}

impl Hints {
    fn new(program: &quench_runtime::ResidualProgram) -> Self {
        let mut names: Vec<_> = program
            .atoms
            .iter()
            .enumerate()
            .map(|(atom, name)| (name, Atom::try_from(atom).expect("validated atom index")))
            .collect();
        names.sort_unstable_by_key(|&(name, _)| name);
        let constant_names = program
            .constants
            .iter()
            .map(|constant| match constant {
                Constant::String(name) => names
                    .binary_search_by(|(candidate, _)| candidate.cmp(&name.as_ref()))
                    .ok()
                    .map(|index| names[index].1),
                _ => None,
            })
            .collect();
        let atoms = vec![Candidates::new(); program.atoms.len()];
        Self {
            methods: atoms.clone(),
            named: atoms,
            captured: Vec::new(),
            offsets: Vec::with_capacity(program.function_count() + 1),
            parents: Vec::with_capacity(program.function_count()),
            params: Vec::with_capacity(program.function_count()),
            constant_names,
        }
    }

    /// The bodies the slot a capture of function `id` reads holds. The lexical owner and
    /// source slot come from the same layout as capture execution: this identifies a possible
    /// body, never the closure; admission checks its body, and captures read its environment.
    fn captured(&self, id: usize, instruction: WideInstruction) -> Option<&Candidates> {
        let owner = (0..=instruction.capture_depth()).try_fold(id, |owner, _| {
            self.parents
                .get(owner)
                .copied()
                .flatten()
                .map(|parent| parent as usize)
        })?;
        let end = self
            .offsets
            .get(owner + 1)
            .copied()
            .unwrap_or(self.captured.len());
        self.captured[self.offsets[owner]..end].get(usize::from(instruction.capture_slot()))
    }



    /// The atom that a method store names: a store to a register receiver, a field definition, or a method
    /// definition under a name.
    fn method_store_atom(
        instruction: WideInstruction,
        definitions: &[Option<Definition>],
    ) -> Option<Atom> {
        let decoded = crate::compiled::decoded(instruction);
        let decoded = decoded.as_ref();
        // A store to a register receiver names its atom; a store to `this` names none.
        if facts::is_register_set_field_operation(decoded) || facts::is_define_field_operation(decoded) {
            Some(instruction.atom_index())
        } else if facts::is_define_property_record_operation(decoded)
            && matches!(
                instruction.property_definition_mode(),
                Some(PropertyDefinitionMode::Method | PropertyDefinitionMode::ReadonlyMethod)
            )
            && let Some(Definition::Name(atom)) = definitions[usize::from(instruction.register_c())]
        {
            Some(atom)
        } else {
            None
        }
    }

    /// Notes `target` stored as a data property, or as a method record's of a literal name:
    /// class definitions use an explicit key register, and a computed key or accessor
    /// result remains dynamic.
    fn note_method(
        &mut self,
        instruction: WideInstruction,
        target: u32,
        definitions: &[Option<Definition>],
    ) {
        if let Some(atom) = Self::method_store_atom(instruction, definitions) {
            observe(&mut self.methods[atom as usize], target);
        }
    }

    /// What `instruction` of function `id` defines its result as.
    fn definition(
        &self,
        id: usize,
        instruction: WideInstruction,
        definitions: &[Option<Definition>],
    ) -> Option<Definition> {
        let decoded = crate::compiled::decoded(instruction);
        let completed = crate::compiled::decoded_completed(instruction);
        match () {
            _ if facts::is_closure_operation(decoded.as_ref()) => {
                Some(Definition::Closure(instruction.closure_function_index()))
            }
            _ if quench_runtime::staged::Operation::<(), ()>::decode_constant_load(instruction)
                .is_some() =>
            {
                self.constant_names
                    .get(instruction.constant_index())
                    .copied()
                    .flatten()
                    .map(Definition::Name)
            }
            _ if facts::is_move_operation(decoded.as_ref()) => definitions
                .get(usize::from(instruction.register_b()))
                .copied()
                .flatten(),
            _ if facts::is_load_name(instruction)
                || facts::is_global_typeof_operation(decoded.as_ref()) =>
            {
                single(self.named.get(instruction.atom_index() as usize))
            }
            // A store's definition defines no register, so only a load's reaches `definitions`.
            _ if facts::is_load_capture_operation(completed.as_ref()) => {
                single(self.captured(id, instruction))
            }
            _ => None,
        }
    }

    /// The targets a call of `argc` arguments guards among `candidates`: all of them within a
    /// switch's width (`tier_policy::POLYMORPHISM`), else those declaring as many parameters as
    /// it passes, the bodies written for such a call, where those fit; else none. Any choice
    /// is sound: each target sits behind its body guard and every other callee calls generically.
    fn narrow(&self, candidates: &[u32], argc: u16) -> StaticTargets {
        let width = super::super::tier_policy::POLYMORPHISM;
        if candidates.len() <= width {
            return candidates.iter().copied().collect();
        }
        let matching: StaticTargets = candidates
            .iter()
            .copied()
            .filter(|&target| self.params.get(target as usize) == Some(&argc))
            .take(width + 1)
            .collect();
        if matching.len() <= width {
            matching
        } else {
            StaticTargets::new()
        }
    }

    /// The targets of function `id`'s calls, per PC.
    fn targets(&self, id: usize, function: &Function) -> Vec<StaticTargets> {
        let mut methods_by_register = vec![None::<Candidates>; usize::from(function.registers)];
        function.instructions().map(|instruction| {
            let decoded = crate::compiled::decoded(instruction);
            let completed = crate::compiled::decoded_completed(instruction);
            let target = (super::super::meaning_compiled::is_call(instruction)).then(|| methods_by_register[usize::from(instruction.register_b())].as_deref()
                .map(|candidates| self.narrow(candidates, instruction.call_window().count))).flatten().unwrap_or_default();
            let method = match () {
                _ if facts::is_closure_operation(decoded.as_ref()) =>
                    Some(vec![instruction.closure_function_index()]),
                _ if facts::is_get_field_operation(completed.as_ref()) => match instruction.field_lookup() {
                    Some(FieldLookup::Atom { atom, .. }) => self.methods.get(atom as usize).cloned(),
                    _ => None,
                },
                _ if facts::is_load_capture_operation(completed.as_ref()) => self.captured(id, instruction).cloned(),
                _ if facts::is_move_operation(decoded.as_ref()) => methods_by_register[usize::from(instruction.register_b())].clone(),
                _ => None,
            };
            clear_written_hints(&mut methods_by_register, instruction);
            if let Some(register) = instruction.defined_register() { methods_by_register[usize::from(register)] = method; }
            // Hints survive control-flow edges, including loops around a local closure. They
            // are hypotheses only: inline admission checks the actual closure/program/body
            // before any callee effect.
            target
        }).collect()
    }
}
