//! The cached field fast paths of a semantic callout: a field read or store whose site the field
//! cache already holds completes its instruction without a step.

use super::*;

/// A field read the cache already holds answers its instruction: the value goes to its result
/// register, or is returned from the frame. `None` leaves the instruction to its step.
pub(super) fn cached_field_read(
    site: &mut Site<'_>,
    instruction: WideInstruction,
    pc: usize,
    next_pc: usize,
) -> Result<Option<JsCalloutStep>, JsError> {
    if !field_read_applies(site, instruction, next_pc) {
        return Ok(None);
    }
    let Some(value) = cached_field_value(site, instruction) else {
        return Ok(None);
    };
    field_read_step(site, instruction, pc, next_pc, value).map(Some)
}

/// Whether `instruction` is a field read whose cached answer the callout may take in place: its
/// result goes to its result register or the frame's return, and it does not write `this`.
fn field_read_applies(site: &Site<'_>, instruction: WideInstruction, next_pc: usize) -> bool {
    quench_runtime::staged::Operation::<u64, ()>::is_field_read(instruction)
        && (instruction.result_flags() == 0
            || instruction.result_flags() == quench_runtime::bytecode::RETURN_REGISTER)
        && !instruction.writes_current_this()
        && (instruction.returns_from_frame() || next_pc < site.body.code.len())
}

/// The value the field cache holds for the atom field `instruction` reads from its receiver
/// register, where the cache hits. The probe is diagnosed.
fn cached_field_value(
    site: &mut Site<'_>,
    instruction: WideInstruction,
) -> Option<quench_runtime::Value> {
    let Some(FieldLookup::Atom {
        base, cache_site, ..
    }) = instruction.field_lookup()
    else {
        return None;
    };
    let receiver_register = base.register_index()?;
    let receiver = site.vm.call_stack.frames[site.dispatch.frame]
        .registers
        .get(usize::from(receiver_register))
        .copied()?;
    let probe = site.vm.cached_field_hit(site.program, receiver, cache_site);
    if site.vm.program_state.programs.js_jit_diagnostics_enabled() {
        site.vm
            .program_state
            .programs
            .record_js_jit_field_cache_probe(
                site.dispatch.program_id,
                site.vm.call_stack.frames[site.dispatch.frame].function,
                cache_site,
                matches!(&probe, quench_runtime::vm::object::FieldCacheProbe::Hit(_)),
            );
    }
    match probe {
        quench_runtime::vm::object::FieldCacheProbe::Hit(value) => Some(value),
        _ => None,
    }
}

/// Completes a field read of `value`: returned from the frame where the instruction returns, else
/// written to its result register with the frame moved on to `next_pc`.
fn field_read_step(
    site: &mut Site<'_>,
    instruction: WideInstruction,
    pc: usize,
    next_pc: usize,
    value: quench_runtime::Value,
) -> Result<JsCalloutStep, JsError> {
    let frame = &mut site.vm.call_stack.frames[site.dispatch.frame];
    if instruction.returns_from_frame() {
        frame.pc = pc;
        frame.pc_is_resume = false;
        return Ok(JsCalloutStep::Stop(JsNativeStep {
            instruction_pc: pc,
            next_pc,
            result: Ok(quench_runtime::vm::StepResult::Return(value)),
        }));
    }
    let destination = frame
        .registers
        .get_mut(usize::from(instruction.result_register()))
        .ok_or_else(|| JsError::validation("native JS field result register is invalid".into()))?;
    *destination = value;
    frame.pc = next_pc;
    frame.pc_is_resume = true;
    Ok(JsCalloutStep::Continue(next_pc))
}

/// A named field store through a register receiver that the cache already holds completes its
/// instruction: the frame moves on to `next_pc`. `None` leaves the instruction to its step.
pub(super) fn cached_field_store(
    site: &mut Site<'_>,
    instruction: WideInstruction,
    next_pc: usize,
) -> Option<JsCalloutStep> {
    if !field_store_applies(site, instruction, next_pc) {
        return None;
    }
    let frame = &site.vm.call_stack.frames[site.dispatch.frame];
    let receiver = frame
        .registers
        .get(usize::from(instruction.register_b()))
        .copied()?;
    let value = frame
        .registers
        .get(usize::from(instruction.register_a()))
        .copied()?;
    if !cached_store_hit(site, instruction, receiver, value) {
        return None;
    }
    let frame = &mut site.vm.call_stack.frames[site.dispatch.frame];
    frame.pc = next_pc;
    frame.pc_is_resume = true;
    Some(JsCalloutStep::Continue(next_pc))
}

/// Whether `instruction` is a named store through a register receiver that the callout may take in
/// place: its result is the frame's own, and it does not return from the frame.
fn field_store_applies(site: &Site<'_>, instruction: WideInstruction, next_pc: usize) -> bool {
    matches!(
        quench_runtime::staged::Operation::<u64, ()>::of(instruction),
        Some(quench_runtime::staged::Operation::SetField { base: Some(_), .. })
    ) && instruction.result_flags() == 0
        && !instruction.returns_from_frame()
        && next_pc < site.body.code.len()
}

/// Whether the field cache holds the store of `value` on `receiver` to the atom field of
/// `instruction`. The probe is diagnosed.
fn cached_store_hit(
    site: &mut Site<'_>,
    instruction: WideInstruction,
    receiver: quench_runtime::Value,
    value: quench_runtime::Value,
) -> bool {
    let hit = site.vm.cached_field_store_hit(
        site.program,
        receiver,
        instruction.atom_index(),
        value,
        instruction.cache_site_index(),
    );
    if site.vm.program_state.programs.js_jit_diagnostics_enabled() {
        site.vm
            .program_state
            .programs
            .record_js_jit_field_store_cache_probe(
                site.dispatch.program_id,
                site.vm.call_stack.frames[site.dispatch.frame].function,
                hit,
            );
    }
    hit
}
