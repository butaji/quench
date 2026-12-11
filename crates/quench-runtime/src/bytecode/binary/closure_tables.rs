//! The tables of what a program's closures close over: each function's closure reads and
//! each nested first-call stub's scopes, which an encoding carries with the records.
use super::{BinaryReader, BinaryWriter};

/// Writes `program`'s closure tables after its records (`read_closure_tables`).
pub(super) fn write_closure_tables(
    out: &mut BinaryWriter,
    program: &crate::bytecode::ResidualProgram,
) {
    write_closure_reads(out, program.closure_reads.as_deref());
    write_first_call_scopes(out, &program.first_call_scopes);
}

/// The closure tables `write_closure_tables` wrote, for a program of `functions` functions.
pub(super) fn read_closure_tables(
    input: &mut BinaryReader<'_>,
    functions: usize,
) -> Result<
    (
        Option<std::rc::Rc<crate::bytecode::ClosureReads>>,
        crate::compile::first_call::FirstCallStubs,
    ),
    String,
> {
    Ok((
        read_closure_reads(input)?,
        read_first_call_scopes(input, functions)?,
    ))
}

/// A program's closure reads (`ClosureReads`), when it has them: per function its parent,
/// whether it is an arrow, its reads (none for its whole chain) and its by-name slots.
fn write_closure_reads(out: &mut BinaryWriter, reads: Option<&crate::bytecode::ClosureReads>) {
    out.u8(u8::from(reads.is_some()));
    let Some(reads) = reads else {
        return;
    };
    out.u32(reads.functions.len() as u32);
    for function in reads.functions.iter() {
        out.option_u32(function.enclosing());
        out.u8(u8::from(function.is_arrow));
        out.u8(u8::from(function.reads.is_some()));
        if let Some(pairs) = &function.reads {
            out.u32(pairs.len() as u32);
            for &(distance, slot) in pairs.iter() {
                out.u32(distance);
                out.u16(slot);
            }
        }
        out.u16s(&function.named_slots);
    }
}

fn read_closure_reads(
    input: &mut BinaryReader<'_>,
) -> Result<Option<std::rc::Rc<crate::bytecode::ClosureReads>>, String> {
    if input.u8()? == 0 {
        return Ok(None);
    }
    let functions = input.list(read_closure_function)?;
    if functions.iter().any(|function| {
        function
            .enclosing()
            .is_some_and(|parent| parent as usize >= functions.len())
    }) {
        return Err("invalid residual closure reads parent".into());
    }
    Ok(Some(std::rc::Rc::new(crate::bytecode::ClosureReads {
        functions: functions.into_boxed_slice(),
        environment_elision: Default::default(),
    })))
}

/// One function's closure reads, as `write_closure_reads` wrote them.
fn read_closure_function(
    input: &mut BinaryReader<'_>,
) -> Result<crate::bytecode::closure_reads::FunctionReads, String> {
    let parent = match input.option_u32()? {
        Some(crate::bytecode::closure_reads::FunctionReads::NO_PARENT) => {
            return Err("invalid residual closure reads parent".into());
        }
        parent => parent,
    };
    let is_arrow = input.u8()? != 0;
    let reads = if input.u8()? != 0 {
        Some(
            input
                .list(|input| Ok((input.u32()?, input.u16()?)))?
                .into_boxed_slice(),
        )
    } else {
        None
    };
    let named_slots = input.u16s()?.into_boxed_slice();
    Ok(crate::bytecode::closure_reads::FunctionReads::new(
        parent,
        is_arrow,
        reads,
        named_slots,
    ))
}

/// The scopes of a program's nested first-call stubs (`ResidualProgram::first_call_scopes`):
/// per stub its id, inherited strictness, scope level count, and the names it reads with each
/// one's level and slot.
fn write_first_call_scopes(
    out: &mut BinaryWriter,
    stubs: &crate::compile::first_call::FirstCallStubs,
) {
    out.u32(stubs.len() as u32);
    for (stub, scopes) in stubs.iter() {
        out.u32(*stub);
        out.bool(scopes.strict());
        out.u16(scopes.levels());
        out.u32(scopes.names().len() as u32);
        for (name, level, slot) in scopes.names().iter() {
            out.string(name);
            out.u16(level);
            out.u16(slot);
        }
    }
}

fn read_first_call_scopes(
    input: &mut BinaryReader<'_>,
    functions: usize,
) -> Result<crate::compile::first_call::FirstCallStubs, String> {
    let stubs = input.list(|input| {
        let stub = input.u32()?;
        let strict = input.bool()?;
        let levels = input.u16()?;
        let names =
            input.list(|input| Ok((input.string()?.to_owned(), input.u16()?, input.u16()?)))?;
        if names.iter().any(|(_, level, _)| *level >= levels) {
            return Err("invalid residual first-call scope level".into());
        }
        let names = names
            .iter()
            .map(|(name, level, slot)| (name.as_str(), *level, *slot))
            .collect();
        Ok((
            stub,
            std::rc::Rc::new(crate::compile::first_call::FirstCallScopes::new(
                levels, names, strict,
            )),
        ))
    })?;
    if stubs.iter().any(|(stub, _)| *stub as usize >= functions)
        || !stubs.is_sorted_by_key(|(stub, _)| *stub)
    {
        return Err("invalid residual first-call stub".into());
    }
    Ok(stubs.into())
}
