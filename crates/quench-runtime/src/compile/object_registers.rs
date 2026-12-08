//! Whole-function scalar replacement of unobservable own data properties.
//!
//! The residual program itself owns the promoted fields, so interpreter recovery
//! and native execution see the same registers and need no virtual-object cache.
use super::CompileScratch;
use crate::bytecode::{
    Atom, FieldLookup, FieldSite, Function, Instr, ObjectSite, REGISTER_MOVE, Superinstruction,
    Traits, WideInstruction,
};
use crate::liveness::{self, MethodArguments, RegisterSet, register_bit};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Aliases {
    may: RegisterSet,
    must: RegisterSet,
}

pub(super) fn promote(
    function: &mut Function,
    methods: &dyn MethodArguments,
    fields: &[FieldSite],
    supers: &[Superinstruction],
    objects: &[ObjectSite],
    scratch: &mut CompileScratch,
) {
    // Exceptional/suspended entries and dynamic binding observers need their own
    // object materialization proof. Keep their original residual program.
    if !function.wide.is_empty()
        || !function.handlers.is_empty()
        || function.is_async
        || function.is_generator
        || function.has_dynamic_scope_access()
    {
        return;
    }
    let mut pc = 0;
    while pc < function.code.len() {
        if let Some(width) = literal_values(function.code[pc]).map(|values| values.len() as u16)
            && let Some(replacements) =
                replacement(function, pc, methods, fields, supers, objects, scratch)
        {
            let next = splice_replacements(function, scratch, replacements, pc);
            function.registers += width;
            pc = next + usize::from(width);
        } else {
            pc += 1;
        }
    }
}

/// Replaces the instruction at each position of `function`'s code by its replacement (or keeps
/// it), relocating the function's metadata. Returns the new position of `pc`.
fn splice_replacements(
    function: &mut Function,
    scratch: &mut CompileScratch,
    replacements: Vec<Option<smallvec::SmallVec<[Instr; 2]>>>,
    pc: usize,
) -> usize {
    let old = std::mem::take(&mut function.code);
    let mut code = scratch.code_buffer(old.len() + 1);
    let map = scratch.remap(old.len());
    for (index, (instruction, replacement)) in old.iter().zip(replacements).enumerate() {
        map[index] = code.len();
        match replacement {
            Some(instructions) => code.extend(instructions),
            None => code.push(*instruction),
        }
    }
    map[old.len()] = code.len();
    super::rewrite::relocate(
        &mut code,
        &mut function.wide,
        &*map,
        &mut function.handlers,
        &mut function.parameter_end_pc,
        &mut function.binding_sites,
        &mut function.source_positions,
        &old,
    );
    let next = map[pc];
    function.code = code;
    scratch.recycle_code(old);
    next
}

/// The registers a plain object literal's allocation takes its values from, in its object
/// site's atom order: a pair's two operands, or a literal's register window. `None` for any
/// other instruction.
fn literal_values(make: Instr) -> Option<smallvec::SmallVec<[u16; 4]>> {
    let op = make.op();
    if op.traits().has(Traits::PAIR_LITERAL_MAKE) {
        Some(smallvec::smallvec![make.b(), make.c()])
    } else if op.traits().has(Traits::WINDOW_LITERAL_MAKE) {
        let window = make.register_window();
        Some((window.base..window.base + window.count).collect())
    } else {
        None
    }
}

/// The registers that may and must hold an alias of the allocation's object at each instruction,
/// to a fixed point over the function's control flow.
fn propagate_aliases(
    function: &Function,
    allocation: usize,
    make: Instr,
    scratch: &mut CompileScratch,
) {
    loop {
        let mut changed = false;
        for (pc, instruction) in function.instructions().enumerate() {
            let Some(before) = scratch.incoming[pc] else {
                continue;
            };
            let definitions = scratch.liveness.transfers[pc].1;
            let mut after = Aliases {
                may: before.may & !definitions,
                must: before.must & !definitions,
            };
            if pc == allocation {
                after.may |= register_bit(make.result_register());
                after.must |= register_bit(make.result_register());
            } else if instruction.op() == REGISTER_MOVE {
                let source = register_bit(instruction.b());
                let destination = register_bit(instruction.result_register());
                if before.may & source != 0 {
                    after.may |= destination;
                }
                if before.must & source != 0 {
                    after.must |= destination;
                }
            }
            changed |= join_successors(scratch, pc, after);
        }
        if !changed {
            break;
        }
    }
}

/// Joins `after` into the incoming aliases of each successor of `pc`; whether any changed.
fn join_successors(scratch: &mut CompileScratch, pc: usize, after: Aliases) -> bool {
    let mut changed = false;
    for (target, _) in scratch.liveness.successors.at(pc) {
        let Some(entry) = scratch.incoming.get_mut(target) else {
            continue;
        };
        let next = entry.map_or(after, |old| Aliases {
            may: old.may | after.may,
            must: old.must & after.must,
        });
        changed |= *entry != Some(next);
        *entry = Some(next);
    }
    changed
}

/// One allocation promoted to scalar registers: its values are copied into the registers after
/// the function's own, one per object-site atom, and every alias-free use reads those registers.
struct Promotion<'a> {
    allocation: usize,
    make: Instr,
    values: smallvec::SmallVec<[u16; 4]>,
    atoms: &'a [Atom],
    first_scalar: u16,
    observable: RegisterSet,
}

type Replacements = Vec<Option<smallvec::SmallVec<[Instr; 2]>>>;

fn replacement(
    function: &Function,
    allocation: usize,
    methods: &dyn MethodArguments,
    fields: &[FieldSite],
    supers: &[Superinstruction],
    objects: &[ObjectSite],
    scratch: &mut CompileScratch,
) -> Option<Replacements> {
    let make = function.code[allocation];
    let values = literal_values(make)?;
    let site = promotable_site(function, make, &values, objects)?;
    seed_flow(function, (methods, fields, supers), scratch)?;
    propagate_aliases(function, allocation, make, scratch);
    allocation_reentry_is_exact(function, allocation, make, scratch)?;
    Promotion {
        allocation,
        make,
        values,
        atoms: &site.atoms,
        first_scalar: function.registers,
        observable: liveness::windows::parameter_mask(function, liveness::Window::FIRST),
    }
    .plan(function, scratch)
}

/// Fills the scratch's transfer and successor tables for `function` in place, and starts the
/// alias flow at its entry with no aliases; `None` where the registers overflow the masks or the
/// budget declines.
fn seed_flow(
    function: &Function,
    (methods, fields, supers): (&dyn MethodArguments, &[FieldSite], &[Superinstruction]),
    scratch: &mut CompileScratch,
) -> Option<()> {
    if !liveness::buffers::transfers_into(
        function,
        methods,
        fields,
        supers,
        &mut scratch.liveness.transfers,
    ) {
        return None;
    }
    scratch.liveness.successors.refill(function);
    scratch.incoming.clear();
    scratch.incoming.resize(function.code.len(), None);
    scratch.incoming[0] = Some(Aliases {
        may: RegisterSet::default(),
        must: RegisterSet::default(),
    });
    Some(())
}

/// The object site of an allocation whose field atoms are distinct and match its values one to
/// one, when its scalar registers fit the function's register space.
fn promotable_site<'a>(
    function: &Function,
    make: Instr,
    values: &[u16],
    objects: &'a [ObjectSite],
) -> Option<&'a ObjectSite> {
    // Exhausting the transfer domain's mask representation leaves the original allocation intact.
    if function.registers.checked_add(values.len() as u16)? > liveness::ROOT_MAP_REGISTERS {
        return None;
    }
    if make.result_flags() != 0 {
        return None;
    }
    let site = objects.get(make.object_site_index())?;
    let atoms = &site.atoms;
    let distinct = atoms
        .iter()
        .enumerate()
        .all(|(index, atom)| !atoms[..index].contains(atom));
    (!atoms.is_empty() && atoms.len() == values.len() && distinct).then_some(site)
}

/// Admits the promotion when an earlier alias of the allocation can never be live at it again.
///
/// An allocation a loop repeats makes a fresh object each time; the promoted registers
/// stand for the latest one. That is exact while no other register still names an
/// earlier one where the allocation runs again: the only live alias it may find is the
/// result register, which the allocation redefines (dead copies are redefined before use).
/// The solve is needed only when an earlier alias may reach the allocation at all: with none,
/// the test below holds whatever the live set is, and `transfers` already proved it solvable.
fn allocation_reentry_is_exact(
    function: &Function,
    allocation: usize,
    make: Instr,
    scratch: &mut CompileScratch,
) -> Option<()> {
    let reached = scratch.incoming[allocation]?;
    let escaping = reached.may & !register_bit(make.result_register());
    if escaping == 0 {
        return Some(());
    }
    // The transfer and successor tables above are this function's, so the solve reuses them.
    let transfers = std::mem::take(&mut scratch.liveness.transfers);
    let successors = std::mem::take(&mut scratch.liveness.successors);
    let live =
        liveness::analyze_wide_with(function, &transfers, &successors, &mut scratch.liveness);
    scratch.liveness.transfers = transfers;
    scratch.liveness.successors = successors;
    (escaping & live[allocation] == 0).then_some(())
}

impl Promotion<'_> {
    fn scalar_register(&self, atom: Atom) -> Option<u16> {
        self.atoms
            .iter()
            .position(|candidate| *candidate == atom)
            .map(|index| self.first_scalar + index as u16)
    }

    /// The replacement of every instruction the promoted object reaches, or `None` when one of
    /// them observes it.
    fn plan(&self, function: &Function, scratch: &CompileScratch) -> Option<Replacements> {
        let mut replacements = vec![None; function.code.len()];
        for (pc, instruction) in function.instructions().enumerate() {
            let Some(aliases) = scratch.incoming[pc] else {
                continue;
            };
            if aliases.may & self.observable != 0 {
                return None;
            }
            let uses = scratch.liveness.transfers[pc].0 & aliases.may;
            replacements[pc] = if pc == self.allocation {
                Some(self.materialize(uses)?)
            } else if uses != 0 {
                Some(self.forward_use(instruction, aliases, uses)?)
            } else {
                None
            };
        }
        Some(replacements)
    }

    /// The allocation becomes one register move per value into its scalar registers.
    fn materialize(&self, uses: RegisterSet) -> Option<smallvec::SmallVec<[Instr; 2]>> {
        if uses != 0 || register_bit(self.make.result_register()) & self.observable != 0 {
            return None;
        }
        Some(
            self.values
                .iter()
                .enumerate()
                .map(|(index, value)| {
                    Instr::new(
                        REGISTER_MOVE,
                        self.first_scalar + index as u16,
                        *value,
                        0,
                        0,
                    )
                })
                .collect(),
        )
    }

    /// The replacement of an instruction that reads or writes fields of the promoted object.
    fn forward_use(
        &self,
        instruction: WideInstruction,
        aliases: Aliases,
        uses: RegisterSet,
    ) -> Option<smallvec::SmallVec<[Instr; 2]>> {
        if uses & !aliases.must != 0 {
            return None;
        }
        let op = instruction.op();
        if op == REGISTER_MOVE
            && instruction.result_flags() == 0
            && register_bit(instruction.result_register()) & self.observable == 0
        {
            Some(smallvec::SmallVec::new())
        } else if op.traits().has(Traits::FIELD_LEAF) && instruction.result_flags() == 0 {
            self.forward_field_read(instruction, uses)
        } else if op.traits().has(Traits::NAMED_FIELD_WRITE) {
            self.forward_field_write(instruction, aliases, uses)
        } else {
            None
        }
    }

    fn forward_field_read(
        &self,
        instruction: WideInstruction,
        uses: RegisterSet,
    ) -> Option<smallvec::SmallVec<[Instr; 2]>> {
        let FieldLookup::Atom { atom, base, .. } = instruction.field_lookup()? else {
            return None;
        };
        if uses != register_bit(base.register_index()?) {
            return None;
        }
        Some(smallvec::smallvec![Instr::new(
            REGISTER_MOVE,
            instruction.result_register(),
            self.scalar_register(atom)?,
            0,
            0
        )])
    }

    fn forward_field_write(
        &self,
        instruction: WideInstruction,
        aliases: Aliases,
        uses: RegisterSet,
    ) -> Option<smallvec::SmallVec<[Instr; 2]>> {
        if uses != register_bit(instruction.b()) || aliases.may & register_bit(instruction.a()) != 0
        {
            return None;
        }
        Some(smallvec::smallvec![Instr::new(
            REGISTER_MOVE,
            self.scalar_register(instruction.imm())?,
            instruction.a(),
            0,
            0
        )])
    }
}
