use super::*;

impl BcFunction {
    /// The pcs a pass may not fuse across or into: the region boundaries and every jump target.
    pub(in crate::compile) fn protected_positions(&self) -> crate::bitset::BitSet {
        let mut protected = region_boundaries(
            self.code.len(),
            &self.handlers,
            self.parameter_end_pc,
            &self.binding_sites,
        );
        for instruction in &self.code {
            let instruction = widen(*instruction, &self.wide);
            if let Some(target) = instruction.immediate_as(ImmediateRole::JumpTarget) {
                protected.insert(target as usize);
            }
        }
        protected
    }
}

/// Positions that open or close a handler or parameter region, or resume a binding site.
pub(super) fn region_boundaries(
    length: usize,
    handlers: &[crate::bytecode::Handler],
    parameter_end_pc: u32,
    binding_sites: &[crate::bytecode::BindingSite],
) -> crate::bitset::BitSet {
    let mut protected = crate::bitset::BitSet::new(length + 1);
    for handler in handlers {
        protected.insert(handler.start as usize);
        protected.insert(handler.end as usize);
        protected.insert(handler.target as usize);
        if let Some(target) = handler.return_target {
            protected.insert(target as usize);
        }
    }
    if parameter_end_pc != 0 {
        protected.insert(parameter_end_pc as usize);
    }
    // A site's resume PC belongs to the preceding operation. Preserve this
    // boundary so fusion cannot merge that operation with its successor.
    for site in binding_sites {
        protected.insert(site.resume_pc as usize);
    }
    protected
}

pub(super) fn apply_rule(
    recipe: Recipe,
    first: Instr,
    second: Instr,
    field_sites: &mut SiteTable<'_, FieldSite>,
    source_positions: &crate::bytecode::SourcePositions,
    pc: usize,
    second_pc: usize,
) -> Option<Instr> {
    let replacement = apply_recipe(recipe, first, second, field_sites)?;
    let replacement = sound_replacement(first, second, replacement)?;
    if matches!(recipe, Recipe::GetSetThis)
        && let Some(crate::bytecode::FieldLookup::Site(index)) = replacement.field_lookup()
    {
        // The source offset in effect at a pc, found by the table's own lookup rather than a
        // decoded copy of the whole table.
        let at = |pc: usize| {
            u32::try_from(pc)
                .ok()
                .and_then(|pc| source_positions.at(pc))
        };
        let site = &mut field_sites[index];
        if site.sources[0] == FieldSite::NO_SOURCE {
            site.sources[0] = FieldSite::source_word(at(pc));
        }
        site.sources[crate::bytecode::FieldPart::Sink as usize] =
            FieldSite::source_word(at(second_pc));
    }
    Some(replacement)
}

pub(super) fn sound_replacement(first: Instr, second: Instr, replacement: Instr) -> Option<Instr> {
    replacement
        .effect()
        .contains(first.effect().union(second.effect()))
        .then_some(replacement)
}

/// Installs `code`, the rebuilt `old` code of `function` in which each old pc sits at `map[pc]`:
/// relocates the function's jumps, handlers and positions onto it. Returns `old` for the caller
/// to recycle.
pub(in crate::compile) fn install_rebuilt_code(
    function: &mut BcFunction,
    mut code: Vec<Instr>,
    map: &[usize],
    old: Vec<Instr>,
) -> Vec<Instr> {
    relocate(
        &mut code,
        &mut function.wide,
        map,
        &mut function.handlers,
        &mut function.parameter_end_pc,
        &mut function.binding_sites,
        &mut function.source_positions,
        &old,
    );
    function.code = code;
    old
}

#[allow(clippy::too_many_arguments)]
pub(in crate::compile) fn relocate(
    code: &mut [Instr],
    wide: &mut [WideInstruction],
    map: &[usize],
    handlers: &mut [crate::bytecode::Handler],
    parameter_end_pc: &mut u32,
    binding_sites: &mut [crate::bytecode::BindingSite],
    source_positions: &mut crate::bytecode::SourcePositions,
    old_code: &[Instr],
) {
    relocate_jump_targets(code, wide, map);
    relocate_handlers(handlers, map);
    if *parameter_end_pc != 0 {
        *parameter_end_pc = map[*parameter_end_pc as usize] as u32;
    }
    for site in binding_sites {
        site.resume_pc = map[site.resume_pc as usize] as u32;
    }
    relocate_source_positions(code.len(), source_positions, old_code, wide, map);
}

pub(super) fn relocate_source_positions(
    code_len: usize,
    source_positions: &mut crate::bytecode::SourcePositions,
    old_code: &[Instr],
    wide: &[WideInstruction],
    map: &[usize],
) {
    let relocated = push_relocated_positions(code_len, source_positions, old_code, wide, map);
    *source_positions = relocated.freeze();
}

/// Streams the surviving entries of `source_positions` into the relocated table, in pc order.
pub(super) fn push_relocated_positions(
    code_len: usize,
    source_positions: &crate::bytecode::SourcePositions,
    old_code: &[Instr],
    wide: &[WideInstruction],
    map: &[usize],
) -> crate::bytecode::SourcePositionsBuilder {
    let mut survivors = surviving_positions(source_positions, old_code, map);
    // Relocation keeps or drops entries, so the old coding bounds the new one's.
    let mut relocated =
        crate::bytecode::SourcePositionsBuilder::with_capacity(source_positions.coded_len());
    let mut origin_pc = 0;
    let mut effective = None;
    let mut previous_location = None;

    for new_pc in 0..code_len {
        origin_pc = first_origin_from(origin_pc, new_pc, old_code, map);
        // An instruction a rewrite inserted after its origin's first shares its position.
        if map.get(origin_pc) != Some(&new_pc) {
            continue;
        }
        let anchor = origin_pc;
        origin_pc += 1;
        effective = effective_entry_at(&mut survivors, anchor, effective);
        let Some(entry) = effective else {
            continue;
        };
        let location = entry.offset;
        if repeats_unobservably(previous_location, location, old_code[anchor], wide) {
            continue;
        }
        relocated.push(crate::bytecode::SourceOffset {
            pc: new_pc as u32,
            offset: location,
        });
        previous_location = Some(location);
    }
    relocated
}

/// The entries of `source_positions` whose old instruction survives the relocation.
pub(super) fn surviving_positions<'p>(
    source_positions: &'p crate::bytecode::SourcePositions,
    old_code: &'p [Instr],
    map: &'p [usize],
) -> std::iter::Peekable<impl Iterator<Item = crate::bytecode::SourceOffset> + 'p> {
    source_positions
        .iter()
        .filter(move |position| source_instruction_survives(position.pc as usize, old_code, map))
        .peekable()
}

/// The last entry at or before `anchor` among the survivors, or `effective` when none is.
pub(super) fn effective_entry_at(
    survivors: &mut std::iter::Peekable<impl Iterator<Item = crate::bytecode::SourceOffset>>,
    anchor: usize,
    mut effective: Option<crate::bytecode::SourceOffset>,
) -> Option<crate::bytecode::SourceOffset> {
    while survivors
        .peek()
        .is_some_and(|position| position.pc as usize <= anchor)
    {
        effective = survivors.next();
    }
    effective
}

/// The first old instruction from `origin_pc` on that survives and does not map before `new_pc`.
pub(super) fn first_origin_from(
    mut origin_pc: usize,
    new_pc: usize,
    old_code: &[Instr],
    map: &[usize],
) -> usize {
    while origin_pc < old_code.len()
        && (!source_instruction_survives(origin_pc, old_code, map) || map[origin_pc] < new_pc)
    {
        origin_pc += 1;
    }
    origin_pc
}

/// Whether an entry at `location` repeats the previous kept one, so it is dropped. Call anchors
/// are observable even when their location matches a preceding Move that a later pass may remove.
pub(super) fn repeats_unobservably(
    previous_location: Option<u32>,
    location: u32,
    anchor: Instr,
    wide: &[WideInstruction],
) -> bool {
    previous_location == Some(location)
        && widen(anchor, wide).op().control_flow_layout() != ControlFlowLayout::Call
}

pub(super) fn source_instruction_survives(
    old_pc: usize,
    old_code: &[Instr],
    map: &[usize],
) -> bool {
    old_code[old_pc].op() != NOP || map[old_pc] != map[old_pc + 1]
}

/// Points every jump of `code` (and of the wide table) at its target's new position.
fn relocate_jump_targets(code: &mut [Instr], wide: &mut [WideInstruction], map: &[usize]) {
    for instruction in code.iter_mut() {
        let decoded = widen(*instruction, wide);
        if decoded.op().immediate_role() != ImmediateRole::JumpTarget {
            continue;
        }
        // A wide instruction's target lives in the wide table, which each relocation visits
        // once: packed code refers to every wide entry at most once.
        if instruction.is_wide() {
            let entry = crate::bytecode::wide_entry_mut(wide, *instruction);
            entry.set_jump_target(map[entry.jump_target() as usize] as u32);
        } else {
            let target = map[instruction.jump_target() as usize] as u32;
            assert!(instruction.try_set_jump_target(target));
        }
    }
}

/// Moves each handler's bounds and targets to their new positions.
fn relocate_handlers(handlers: &mut [crate::bytecode::Handler], map: &[usize]) {
    for handler in handlers {
        handler.start = map[handler.start as usize] as u32;
        handler.end = map[handler.end as usize] as u32;
        handler.target = map[handler.target as usize] as u32;
        if let Some(target) = handler.return_target.as_mut() {
            *target = map[*target as usize] as u32;
        }
    }
}
