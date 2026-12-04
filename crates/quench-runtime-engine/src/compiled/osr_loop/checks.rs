//! Part of the OSR loop analysis (split out of `osr_loop.rs`).

use super::*;

/// The Number registers of the region (`Role::Scalar` of Float64) and its tagged registers (a scalar or array element of
/// the tagged representation).
pub(crate) fn register_roles(admission: &Admission<'_>) -> (Vec<Register>, Vec<Register>) {
    let numbers = admission
        .roles
        .iter()
        .filter(|(_, role)| **role == Role::Scalar(Representation::Float64))
        .map(|(register, _)| *register)
        .collect();
    let tagged = admission
        .roles
        .iter()
        .filter(|(_, role)| {
            matches!(
                role,
                Role::Scalar(Representation::Tagged)
                    | Role::Array {
                        elements: Representation::Tagged,
                        ..
                    }
            )
        })
        .map(|(register, _)| *register)
        .collect();
    (numbers, tagged)
}

/// The captures the region stores to (`StoreCapture` at depth zero) and those it only reads.
// HAND-WRITTEN [Operation StoreCapture; dispatches per opcode or row]
// Why: the u-jit lane lowering decides this instruction's meaning itself instead of projecting its staged row.
// Delete by: deleting the u-jit lane family whole; the residual (Emit over staged rows) and the b-jit stencils already cover every mode.
pub(crate) fn split_stored_captures(
    captures: Vec<u16>,
    instructions: &[WideInstruction],
) -> (Vec<u16>, Vec<u16>) {
    let stored: std::collections::BTreeSet<u16> = instructions
        .iter()
        .filter(|instruction| {
            quench_runtime::staged::meaning_facts::is_store_capture_operation(
                Operation::<(), ()>::decode(**instruction, DecodeContext::EMPTY).as_ref(),
            ) && instruction.capture_depth() == 0
        })
        .map(|instruction| instruction.capture_slot())
        .collect();
    captures.into_iter().partition(|slot| stored.contains(slot))
}

/// The admission of a region's instructions before any is admitted: nothing yet proved, its allocations boxed.
pub(crate) fn empty_admission<'c>(
    constants: &'c [Value],
    instructions: &[WideInstruction],
) -> Admission<'c> {
    Admission {
        constants,
        boxed: boxed(instructions),
        roles: std::collections::BTreeMap::new(),
        captures: Vec::new(),
        fields: Vec::new(),
        numbers: std::collections::BTreeMap::new(),
        values: std::collections::BTreeMap::new(),
        field_arrays: std::collections::BTreeMap::new(),
    }
}

/// The names the region stores on a receiver it never rewrites: a store on `this`, or on a register no instruction defines.
pub(crate) fn stored_fixed_names(
    instructions: &[WideInstruction],
    written: &std::collections::BTreeSet<Register>,
) -> std::collections::BTreeSet<(quench_runtime::bytecode::Atom, FieldReceiver)> {
    instructions
        .iter()
        .filter(|instruction| admitted_store(**instruction))
        .filter_map(|instruction| match instruction.field_store_register() {
            None => Some((instruction.atom_index(), FieldReceiver::This)),
            Some(receiver) if !written.contains(&receiver) => {
                Some((instruction.atom_index(), FieldReceiver::Register(receiver)))
            }
            Some(_) => None,
        })
        .collect()
}

/// The tagged registers of the region (`tagged_registers_with_failure`), or the rejection at the instruction that failed.
pub(crate) fn tagged_or_reject(
    instructions: &[WideInstruction],
    constants: &[Value],
    objects: &std::collections::BTreeSet<Register>,
    paths: &std::collections::BTreeMap<Register, FieldPath>,
    dynamic_arrays: &std::collections::BTreeSet<Register>,
    header: u32,
) -> Result<std::collections::BTreeSet<Register>, RegionAnalysisFailure> {
    match tagged_registers_with_failure(
        instructions,
        constants,
        &objects.iter().chain(paths.keys()).copied().collect(),
        dynamic_arrays,
        header,
    ) {
        Ok(tagged) => Ok(tagged),
        Err(failure_offset) => {
            trace_tagged_compares(instructions, constants, header);
            Err(RegionAnalysisFailure::at(
                RegionRejection::UnsupportedInstruction(instructions[failure_offset].op() as u16),
                header,
                failure_offset,
            ))
        }
    }
}

/// Traces the compare jumps of a region whose tagged registers fail (`QUENCH_JS_JIT_OSR_TAGGED_REJECT`).
pub(crate) fn trace_tagged_compares(
    instructions: &[WideInstruction],
    constants: &[Value],
    header: u32,
) {
    if quench_runtime::trace::Channel::OsrReject.on() {
        for (offset, instruction) in instructions
            .iter()
            .copied()
            .enumerate()
            .filter(|(_, instruction)| quench_runtime::staged::compare_jump(instruction.op()))
        {
            let operand = |operand: Operand| {
                let constant = (operand.kind() == Some(OperandKind::Constant))
                    .then(|| constants.get(usize::from(operand.payload())).copied());
                (operand.kind(), operand.payload(), constant.flatten())
            };
            eprintln!(
                "QUENCH_JS_JIT_OSR_TAGGED_REJECT header={header} offset={offset} binary_operator={} equality={:?} number_relation={:?} operand_b={:?} operand_c={:?}",
                instruction.binary_operator_field(),
                quench_runtime::vm::operations::equality_operator(
                    instruction.binary_operator_field()
                ),
                quench_runtime::vm::operations::NumberRelation::from_operator(
                    instruction.binary_operator_field()
                ),
                operand(instruction.operand_b()),
                operand(instruction.operand_c()),
            );
        }
    }
}

/// The held registers' paths, interned as fields the region reads as held (`held`), each with its field index.
pub(crate) fn held_fields(
    admission: &mut Admission<'_>,
    paths: std::collections::BTreeMap<Register, FieldPath>,
) -> std::collections::BTreeMap<Register, (FieldPath, usize)> {
    paths
        .into_iter()
        .map(|(register, path)| {
            let index = intern_field(&mut admission.fields, &path, true);
            (register, (path, index))
        })
        .collect()
}

/// A mutable field is one own-data Number cell. Every same-name read must name that exact unchanged receiver; a different
/// receiver may alias it. Its stores must remain Numbers, so no write can invalidate its view or require a reference barrier.
/// Nested and tagged paths retain snapshot semantics.
pub(crate) fn check_field_stores(
    admission: &Admission<'_>,
    instructions: &[WideInstruction],
    field_stores: &std::collections::BTreeMap<u32, usize>,
    field_store_sites: &[FieldStore],
    stored_fixed: &std::collections::BTreeSet<(quench_runtime::bytecode::Atom, FieldReceiver)>,
    header: u32,
) -> Result<(), RegionAnalysisFailure> {
    for (offset, index) in field_stores {
        let store = &field_store_sites[*index];
        // A read through another receiver the name is stored on is that store's to check.
        let reads = admission.fields.iter().filter(|field| {
            field.atom == store.atom
                && (field.receiver == store.receiver
                    || !stored_fixed.contains(&(field.atom, field.receiver)))
        });
        for field in reads {
            if !store.matches(field)
                || field.tagged
                || admission
                    .roles
                    .get(&instructions[*offset as usize].register_a())
                    != Some(&Role::Scalar(Representation::Float64))
            {
                return Err(RegionAnalysisFailure::at(
                    RegionRejection::FieldMutation,
                    header,
                    *offset as usize,
                ));
            }
        }
    }
    Ok(())
}

/// The identity branches of the region's instructions, by their PC.
pub(crate) fn identity_branch_map(
    instructions: &[WideInstruction],
    constants: &[Value],
    header: u32,
) -> std::collections::BTreeMap<u32, IdentityBranch> {
    let mut identity_branches = std::collections::BTreeMap::new();
    for (offset, instruction) in instructions.iter().copied().enumerate() {
        let Some(branch) = identity_branch(instruction, constants) else {
            continue;
        };
        identity_branches.insert(header + offset as u32, branch);
    }
    identity_branches
}

/// The field limits of the region: its fields and its field stores.
pub(crate) fn check_field_limits(
    admission: &Admission<'_>,
    field_store_sites: &[FieldStore],
    backedge: u32,
) -> Result<(), RegionAnalysisFailure> {
    if admission.fields.len() > MAX_REGION_FIELDS {
        return Err(RegionAnalysisFailure {
            reason: RegionRejection::FieldLimit,
            pc: backedge,
        });
    }
    if field_store_sites.len() > MAX_REGION_FIELD_STORES {
        return Err(RegionAnalysisFailure {
            reason: RegionRejection::FieldStoreLimit,
            pc: backedge,
        });
    }
    Ok(())
}

/// Entry-snapshot reads require a stable receiver. Direct one-step reads can instead probe the current receiver at each
/// instruction; nested paths, held paths, and field-backed arrays retain the entry-snapshot contract.
pub(crate) fn check_read_receivers(
    admission: &Admission<'_>,
    instructions: &[WideInstruction],
    field_reads: &std::collections::BTreeMap<u32, usize>,
    dynamic_field_reads: &std::collections::BTreeMap<u32, usize>,
    header: u32,
) -> Result<(), RegionAnalysisFailure> {
    if let Some((index, write_offset)) =
        redefined_read_receiver(admission, instructions, field_reads, dynamic_field_reads)
    {
        let field = &admission.fields[index];
        if quench_runtime::trace::Channel::OsrReject.on() {
            eprintln!(
                "QUENCH_JS_JIT_OSR_FIELD_REJECT header={header} reason=read_receiver_redefined atom={} receiver={:?} write_offset={write_offset}",
                field.atom, field.receiver,
            );
        }
        return Err(RegionAnalysisFailure::at(
            RegionRejection::FieldMutation,
            header,
            write_offset,
        ));
    }
    Ok(())
}

/// The first field whose receiver the region writes before a read of it that the region does not
/// keep dynamic: its index and the PC of the write.
fn redefined_read_receiver(
    admission: &Admission<'_>,
    instructions: &[WideInstruction],
    field_reads: &std::collections::BTreeMap<u32, usize>,
    dynamic_field_reads: &std::collections::BTreeMap<u32, usize>,
) -> Option<(usize, usize)> {
    admission
        .fields
        .iter()
        .enumerate()
        .find_map(|(index, field)| {
            let FieldReceiver::Register(register) = field.receiver else {
                return None;
            };
            let write_offset = instructions
                .iter()
                .position(|instruction| instruction.defined_register() == Some(register))?;
            let uses: Vec<u32> = field_reads
                .iter()
                .filter_map(|(offset, used)| (*used == index).then_some(*offset))
                .collect();
            (!uses.is_empty()
                && uses
                    .iter()
                    .any(|offset| !dynamic_field_reads.contains_key(offset)))
            .then_some((index, write_offset))
        })
}

/// The role limits of the region: its registers, which must lie below `registers`, and its captures.
pub(crate) fn check_role_limits(
    admission: &Admission<'_>,
    registers: usize,
    backedge: u32,
) -> Result<(), RegionAnalysisFailure> {
    if admission
        .roles
        .keys()
        .any(|register| usize::from(*register) >= registers)
        || admission.roles.len() > MAX_REGION_REGISTERS
    {
        return Err(RegionAnalysisFailure {
            reason: RegionRejection::RegisterLimit,
            pc: backedge,
        });
    }
    if admission.captures.len() > MAX_REGION_CAPTURES {
        return Err(RegionAnalysisFailure {
            reason: RegionRejection::CaptureLimit,
            pc: backedge,
        });
    }
    Ok(())
}

/// The arrays the region indexes: the registers of array role that are no dynamic array and are indexed, then each held
/// array register a field's value is read from (`field_arrays`).
pub(crate) fn array_uses(
    admission: &Admission<'_>,
    instructions: &[WideInstruction],
    dynamic_arrays: &std::collections::BTreeSet<Register>,
    held: &std::collections::BTreeMap<Register, (FieldPath, usize)>,
    backedge: u32,
) -> Result<Vec<ArrayUse>, RegionAnalysisFailure> {
    let mut arrays: Vec<ArrayUse> = admission
        .roles
        .iter()
        .filter_map(|(register, role)| match role {
            Role::Array { written, .. }
                if !dynamic_arrays.contains(register)
                    && instructions.iter().any(|instruction| {
                        quench_runtime::staged::indexes_receiver(instruction.op())
                            && object_reads(*instruction) == Some(*register)
                    }) =>
            {
                Some(ArrayUse {
                    register: *register,
                    written: *written,
                    field: None,
                })
            }
            Role::Scalar(_) | Role::Array { .. } => None,
        })
        .collect();
    push_field_arrays(admission, instructions, held, &mut arrays);
    if arrays.len() > MAX_REGION_ARRAYS {
        return Err(RegionAnalysisFailure {
            reason: RegionRejection::ArrayLimit,
            pc: backedge,
        });
    }
    Ok(arrays)
}

/// The held array registers a field's value is read from, as field arrays: a held register that only field
/// reads read as an object indexes nothing, so it is none.
fn push_field_arrays(
    admission: &Admission<'_>,
    instructions: &[WideInstruction],
    held: &std::collections::BTreeMap<Register, (FieldPath, usize)>,
    arrays: &mut Vec<ArrayUse>,
) {
    for (register, written) in &admission.field_arrays {
        if !instructions.iter().any(|instruction| {
            quench_runtime::staged::indexes_receiver(instruction.op())
                && object_reads(*instruction) == Some(*register)
        }) {
            continue;
        }
        arrays.push(ArrayUse {
            register: *register,
            written: *written,
            field: Some(held[register].1),
        });
    }
}
