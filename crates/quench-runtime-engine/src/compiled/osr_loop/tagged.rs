//! Part of the OSR loop analysis (split out of `osr_loop.rs`).

use super::*;

/// Traces a tagged-register rejection at `offset` (`QUENCH_TRACE=osr-reject`).
pub(crate) fn trace_tagged_reject(header: u32, offset: usize, result: Register, reason: &str) {
    if quench_runtime::trace::Channel::OsrReject.on() {
        eprintln!(
            "QUENCH_JS_JIT_OSR_TAGGED_REJECT header={header} offset={offset} reason={reason} result={result}"
        );
    }
}

/// Registers whose bytecode definitions must stay tagged because a nullish comparison
/// branch observes them. Propagate that fact along moves and through constants; other
/// definitions need a general value denotation before they can be admitted.
pub(crate) fn tagged_registers_with_failure(
    instructions: &[WideInstruction],
    constants: &[Value],
    held: &std::collections::BTreeSet<Register>,
    dynamic_arrays: &std::collections::BTreeSet<Register>,
    header: u32,
) -> Result<std::collections::BTreeSet<Register>, usize> {
    let numeric_uses: std::collections::BTreeSet<Register> = instructions
        .iter()
        .copied()
        .filter(|instruction| !is_move_row(*instruction))
        .flat_map(number_reads)
        .collect();
    let mut tagged: std::collections::BTreeSet<Register> =
        tag_sources(instructions, constants, dynamic_arrays, &numeric_uses)
            .chain(held.iter().copied())
            .chain(callee_and_receiver_tags(instructions))
            .chain(store_tags(instructions))
            .collect();
    propagate_tagged(instructions, constants, header, &mut tagged)?;
    Ok(tagged)
}

/// The registers an instruction of the region tags by its own result or its operands: identity tests, the results of
/// tagged-typed instructions, array reads, call windows, strict tests, and the non-Number constants a load defines.
pub(crate) fn tag_sources<'a>(
    instructions: &'a [WideInstruction],
    constants: &'a [Value],
    dynamic_arrays: &'a std::collections::BTreeSet<Register>,
    numeric_uses: &'a std::collections::BTreeSet<Register>,
) -> impl Iterator<Item = Register> + 'a {
    instructions
        .iter()
        .filter_map(|instruction| {
            identity_branch(*instruction, constants).map(|branch| branch.register)
        })
        .chain(
            instructions
                .iter()
                .filter(|instruction| {
                    reads_type(**instruction)
                        || instruction.op().allocates()
                        || number_comparison(**instruction).is_some()
                })
                .map(|instruction| instruction.result_register()),
        )
        // An entry array's register; a dynamic array's (one the region defines) is tagged by
        // its values' webs instead (`representations`), as its register may hold Numbers too.
        .chain(
            instructions
                .iter()
                .filter_map(|instruction| array_read(*instruction))
                .filter(|register| !dynamic_arrays.contains(register)),
        )
        .chain(call_window_tags(instructions, numeric_uses))
        .chain(constant_tags(instructions, constants))
}

/// The registers a call window tags (`call_window_tagged`) in each instruction of the region.
fn call_window_tags<'a>(
    instructions: &'a [WideInstruction],
    numeric_uses: &'a std::collections::BTreeSet<Register>,
) -> impl Iterator<Item = Register> + 'a {
    instructions
        .iter()
        .enumerate()
        .flat_map(move |(offset, instruction)| {
            call_window_tagged(instructions, numeric_uses, offset, instruction)
        })
}

/// The registers a constant tags: a strict test against a non-Number constant, and a load of a
/// non-Number constant. The register a strict test against a non-Number constant compares is tagged: its value may be a string.
fn constant_tags<'a>(
    instructions: &'a [WideInstruction],
    constants: &'a [Value],
) -> impl Iterator<Item = Register> + 'a {
    instructions
        .iter()
        .filter_map(move |instruction| {
            strict_constant_test(*instruction, constants).map(|(register, _)| register)
        })
        .chain(instructions.iter().filter_map(move |instruction| {
            if !quench_runtime::staged::loads_constant(instruction.op()) {
                return None;
            }
            let (destination, index) =
                (instruction.result_register(), instruction.constant_index());
            constants
                .get(index)?
                .as_number()
                .is_none()
                .then_some(destination)
        }))
}

/// The registers a region's objects and callees hold: a call's callee that only field or element reads define, a field
/// receiver the region's field or element reads give (or one it never writes), and a truthiness test of a value only field
/// reads give (a field may hold an object).
pub(crate) fn callee_and_receiver_tags(
    instructions: &[WideInstruction],
) -> impl Iterator<Item = Register> + '_ {
    // A call's callee that only field or element reads define holds a function (a native one the
    // region calls in place); a register the loop also computes numbers into stays untagged.
    instructions
        .iter()
        .filter(|instruction| quench_runtime::staged::calls_ordinary(instruction.op()))
        .map(|instruction| instruction.register_b())
        .filter(move |callee| loads_alone_define(instructions, *callee, is_receiver_load))
        // A field receiver the region's field or element reads give, or one it never writes (its entry value), holds an object.
        .chain(
            instructions
                .iter()
                .filter(|instruction| quench_runtime::staged::reads_named_field(instruction.op()))
                .filter_map(move |instruction| {
                    let receiver = object_reads(*instruction)?;
                    (loads_alone_define(instructions, receiver, is_receiver_load)
                        || !instructions
                            .iter()
                            .any(|candidate| candidate.defined_register() == Some(receiver)))
                    .then_some(receiver)
                }),
        )
        // A branch on a value only field reads give tests its truthiness tagged:
        // a field may hold an object.
        .chain(
            instructions
                .iter()
                .filter(|instruction| is_truthiness_row(**instruction))
                .filter_map(move |instruction| {
                    let value = instruction.register_a();
                    field_reads_alone_define(instructions, value).then_some(value)
                }),
        )
}

/// The registers a region's stores tag: a store whose receiver the region redefines passes its receiver, and a store of a value
/// only field reads give (which may be an object) is tagged as the VM's cached store takes it.
pub(crate) fn store_tags(instructions: &[WideInstruction]) -> impl Iterator<Item = Register> + '_ {
    // A store whose receiver the region redefines passes its receiver, and a value only
    // field reads give (which may be an object), tagged to the VM's cached store
    // (`LoopRegion::dynamic_field_stores`); a Number result is boxed at the store.
    instructions
        .iter()
        .filter_map(|instruction| {
            instruction.field_store_register().filter(|&receiver| {
                instructions
                    .iter()
                    .any(|candidate| candidate.defined_register() == Some(receiver))
            })
        })
        // Any store of a value only field reads give stores it tagged: it may be an object,
        // which the entry's barrier on the receiver covers (`loop_entry_in_lane`). A strict
        // store to `this` too (richards' schedule: `this.currentTcb = this.currentTcb.link`),
        // whose value an untagged read would take for a Number and decline every entry on.
        .chain(
            instructions
                .iter()
                .filter(|instruction| quench_runtime::staged::stores_field(instruction.op()))
                .filter_map(move |instruction| {
                    let value = instruction.register_a();
                    field_reads_alone_define(instructions, value).then_some(value)
                }),
        )
}

/// Extends `tagged` along moves and type tests to the fixed point where every number definition
/// of a tagged register is one that may carry a boxed value; the offset of one that cannot.
pub(crate) fn propagate_tagged(
    instructions: &[WideInstruction],
    constants: &[Value],
    header: u32,
    tagged: &mut std::collections::BTreeSet<Register>,
) -> Result<(), usize> {
    let boxed = boxed(instructions);
    loop {
        let before = tagged.len();
        for (offset, instruction) in instructions.iter().copied().enumerate().rev() {
            tag_definition(instruction, offset, (constants, header, &boxed), tagged)?;
        }
        if tagged.len() == before {
            return Ok(());
        }
    }
}

/// What one number definition adds to `tagged`, or the offset where it cannot be admitted.
pub(crate) fn tag_definition(
    instruction: WideInstruction,
    offset: usize,
    (constants, header, boxed): (&[Value], u32, &std::collections::BTreeSet<Register>),
    tagged: &mut std::collections::BTreeSet<Register>,
) -> Result<(), usize> {
    let Some(result) = number_definition(instruction) else {
        return Ok(());
    };
    if is_move_row(instruction) {
        let source = instruction.register_b();
        if tagged.contains(&result) || tagged.contains(&source) {
            tagged.insert(result);
            tagged.insert(source);
        }
        return Ok(());
    }
    // A register an allocation also defines is held boxed throughout (`boxed`).
    if !tagged.contains(&result) || boxed.contains(&result) {
        return Ok(());
    }
    match tagged_operand(instruction, constants) {
        Ok(operand) => tagged.extend(operand),
        Err(reason) => {
            trace_tagged_reject(header, offset, result, &reason);
            return Err(offset);
        }
    }
    Ok(())
}

/// The register a tagged number definition `instruction` tags in turn (a type test's operand), or the
/// reason it cannot be admitted: only a definition that may carry a boxed value can be tagged.
pub(crate) fn tagged_operand(
    instruction: WideInstruction,
    constants: &[Value],
) -> Result<Option<Register>, String> {
    let op = instruction.op();
    if quench_runtime::staged::loads_constant(op) {
        return constants
            .get(instruction.constant_index())
            .map(|_| None)
            .ok_or_else(|| "missing_constant".to_owned());
    }
    if carries_boxed(instruction) {
        return Ok(None);
    }
    // A type test reads its operand's tag, and the VM's cell of a heap value
    // (the type-name index exits for one instead).
    if quench_runtime::staged::computes_unary(op) && reads_type(instruction) {
        return Ok(Some(instruction.register_b()));
    }
    Err(format!("unsupported_tagged_definition op={op:?}"))
}

/// Whether `instruction` defines a register that may carry an arbitrary boxed value: an entry
/// capture, a cached field, a global binding, an element, a fresh allocation or a comparison.
pub(crate) fn carries_boxed(instruction: WideInstruction) -> bool {
    let op = instruction.op();
    op.boxes_result()
        || op.allocates()
        || (quench_runtime::staged::computes_binary(op) && number_comparison(instruction).is_some())
}

/// The registers of an ordinary call at `offset` that stay boxed: its callee and the arguments
/// moved into its window from registers no number use reads. A call whose callee a field read
/// defined stays under the existing inliner's representation and ownership rules; dynamic and
/// direct calls leave at this exact PC, so their input window must remain boxed through
/// preceding Moves.
pub(crate) fn call_window_tagged(
    instructions: &[WideInstruction],
    numeric_uses: &std::collections::BTreeSet<Register>,
    offset: usize,
    instruction: &WideInstruction,
) -> Vec<Register> {
    if !quench_runtime::staged::calls_ordinary(instruction.op())
        || callee_read_by_field(instructions, offset, instruction)
    {
        return Vec::new();
    }
    let base = ImmediateLayout::call_window_base(instruction.imm());
    let count = if quench_runtime::staged::calls_array(instruction.op()) {
        1
    } else {
        usize::from(ImmediateLayout::argument_count(instruction.imm()))
    };
    let mut registers = vec![instruction.register_b()];
    registers.extend(
        (0..count)
            .filter_map(|offset| {
                usize::from(base)
                    .checked_add(offset)
                    .and_then(|register| u16::try_from(register).ok())
            })
            .filter(|argument| {
                moved_without_numeric_use(instructions, numeric_uses, offset, *argument)
            }),
    );
    registers
}

/// Whether the call at `offset` reads its callee from a register a field read defined.
pub(crate) fn callee_read_by_field(
    instructions: &[WideInstruction],
    offset: usize,
    call: &WideInstruction,
) -> bool {
    instructions[..offset]
        .iter()
        .rev()
        .find(|candidate| candidate.defined_register() == Some(call.register_b()))
        .is_some_and(|definition| quench_runtime::staged::reads_named_field(definition.op()))
}

/// The register a move defining `value` before `offset` copies, where the latest such definition is a move.
fn move_source(
    instructions: &[WideInstruction],
    offset: usize,
    value: Register,
) -> Option<Register> {
    let definition = instructions[..offset]
        .iter()
        .rev()
        .find(|candidate| candidate.defined_register() == Some(value))?;
    is_move_row(*definition).then(|| definition.register_b())
}

/// Whether `argument` of the call at `offset` is the end of a chain of moves none of whose registers a
/// number use reads, or an alias of one a number use reads.
pub(crate) fn moved_without_numeric_use(
    instructions: &[WideInstruction],
    numeric_uses: &std::collections::BTreeSet<Register>,
    offset: usize,
    argument: Register,
) -> bool {
    let mut value = argument;
    let mut moved_argument = false;
    let mut moved_chain = std::collections::BTreeSet::new();
    loop {
        if !moved_chain.insert(value) {
            break;
        }
        if numeric_uses.contains(&value) {
            return false;
        }
        let numeric_move_alias = instructions.iter().any(|candidate| {
            is_move_row(*candidate)
                && candidate.register_b() == value
                && numeric_uses.contains(&candidate.result_register())
        });
        if numeric_move_alias {
            return false;
        }
        let Some(source) = move_source(instructions, offset, value) else {
            break;
        };
        moved_argument = true;
        value = source;
    }
    moved_argument
}
