//! A program's decoding: each section of an encoding in the order `encode.rs` wrote it, checking
//! every tag, with the function records left in the encoding's region until their first read.

use super::*;
use crate::compile::replay::RewriteRanges;

/// How a decoder reads atoms (`AtomEncoding`).
pub(super) enum ReadAtoms<'a> {
    /// The table, in the program's ids.
    Program,
    /// A compact table, whose names `intern` gives the reader's ids.
    Compact(&'a mut dyn FnMut(&str) -> u32),
    /// The program's own table, whose names `intern` gives the reader's ids.
    Interned(&'a mut dyn FnMut(&str) -> u32),
    /// Only the length of the table the program shares with its reader, written here.
    Shared(&'a mut usize),
}

/// The tables that follow a program's function records: its sites, closure tables and rooms.
struct SiteTables {
    cache_sites: u16,
    method_sites: Vec<MethodSite>,
    method_arguments: Vec<u16>,
    field_sites: Vec<FieldSite>,
    object_sites: Vec<ObjectSite>,
    regexp_literal_sites: Vec<RegExpLiteralSite>,
    literal_templates: Vec<Box<[LiteralStep]>>,
    superinstructions: Vec<Superinstruction>,
    closure_reads: Option<std::rc::Rc<crate::bytecode::ClosureReads>>,
    first_call_scopes: crate::compile::first_call::FirstCallStubs,
    chunk_room: Option<crate::bytecode::chunk_append::KeptChunkRoom>,
    rewrite_room: Option<[usize; 2]>,
}

/// Decodes the encoding in the first `length` bytes of `encoded`, which a program with
/// deferred records keeps: their region is read only as each decodes. `elided` is the
/// source text an encoding left out.
pub(super) fn decode_program(
    encoded: &crate::bytecode::KeptBytes,
    length: usize,
    mut read_atoms: ReadAtoms<'_>,
    elided: Option<crate::bytecode::SourceText>,
) -> Result<crate::bytecode::ResidualProgram, String> {
    let encoding = encoded
        .as_ref()
        .as_ref()
        .get(..length)
        .ok_or("truncated residual")?;
    let region = region_start(encoding)?;
    let region_length = encoding.len() - size_of::<u32>() - region;
    let mut input = BinaryReader::new(&encoding[..region]);
    let mut elided = elided;
    read_magic_and_abi(&mut input)?;
    let head = read_header(encoded, &mut input, &mut elided, &mut read_atoms)?;
    let (functions, ranges, deferred_rewrites) =
        read_function_records(&mut input, region, region_length)?;
    let encoded_records = encoded_records(encoded, input.atoms.clone(), ranges);
    let mut tables = read_site_tables(&mut input, functions.len())?;
    input.finish()?;
    let records = ProgramRecords {
        functions,
        encoded_records,
        rewrite_ranges: RewriteRanges::new(tables.rewrite_room.is_some(), deferred_rewrites),
    };
    let (rewrite_room, chunk_room) = (tables.rewrite_room, tables.chunk_room.take());
    let mut program = assemble_program(head, tables, records);
    restore_rooms(&mut program, rewrite_room, chunk_room.as_ref());
    Ok(program)
}

/// The function records a decoded program keeps beside its tables.
struct ProgramRecords {
    functions: Vec<FunctionSlot>,
    encoded_records: Option<std::rc::Rc<crate::bytecode::EncodedRecords>>,
    rewrite_ranges: RewriteRanges,
}

/// The function records: each function's slot, and for the deferred ones their place in the
/// region, and the functions whose rewrites wait for their first read.
fn read_function_records(
    input: &mut BinaryReader<'_>,
    region: usize,
    region_length: usize,
) -> Result<(Vec<FunctionSlot>, Vec<Option<DeferredRecord>>, Vec<u32>), String> {
    let function_count = input.u32()? as usize;
    let mut functions = Vec::with_capacity(function_count);
    let mut ranges = Vec::with_capacity(function_count);
    let mut deferred_rewrites = Vec::new();
    for index in 0..function_count {
        let entry = input.u8()?;
        if entry > DEFERRED_UNREWRITTEN {
            return Err("invalid residual deferred record flag".into());
        }
        if entry == DEFERRED_UNREWRITTEN {
            deferred_rewrites.push(index as u32);
        }
        let (slot, range) = read_function_entry(input, entry, region, region_length)?;
        functions.push(slot);
        ranges.push(range);
    }
    Ok((functions, ranges, deferred_rewrites))
}

/// One function's entry: its header and record length, then either its deferred place in the
/// region or its record, which decodes now.
fn read_function_entry(
    input: &mut BinaryReader<'_>,
    entry: u8,
    region: usize,
    region_length: usize,
) -> Result<(FunctionSlot, Option<DeferredRecord>), String> {
    let header = read_function_header(input)?;
    let length = input.u32()?;
    if entry != 0 {
        return read_deferred_entry(input, entry, header, length, region, region_length);
    }
    let record = input.take(length as usize)?;
    let mut reader = input.sub_reader(record);
    let unlowered = reader.unlowered;
    let function = read_function(&mut reader, None)?;
    reader.finish()?;
    if !unlowered
        && (function.code.is_empty() || !crate::bytecode::control_flow::is_bounded(&function))
    {
        return Err("unbounded function bytecode".into());
    }
    Ok((FunctionSlot::compiled(function), None))
}

/// A deferred record's place: its offset in the region and its checksum, which must lie within it.
fn read_deferred_entry(
    input: &mut BinaryReader<'_>,
    entry: u8,
    header: crate::bytecode::FunctionHeader,
    length: u32,
    region: usize,
    region_length: usize,
) -> Result<(FunctionSlot, Option<DeferredRecord>), String> {
    let offset = input.u32()? as usize;
    let checksum = input.u64()?;
    if offset
        .checked_add(length as usize)
        .is_none_or(|end| end > region_length)
    {
        return Err("deferred record outside its region".into());
    }
    let start = u32::try_from(region + offset).map_err(|_| "residual records exceed u32")?;
    let record = DeferredRecord::new(
        start,
        length,
        checksum,
        entry >= DEFERRED_UNLOWERED,
        entry == DEFERRED_UNREWRITTEN,
    )
    .ok_or("deferred record exceeds the encoding's record length")?;
    Ok((FunctionSlot::released(header), Some(record)))
}

/// The encoded records of a program with deferred records, which keep the encoding they are read
/// from and its atom ids; none when every record is decoded.
fn encoded_records(
    encoded: &crate::bytecode::KeptBytes,
    atoms: Option<std::rc::Rc<[u32]>>,
    ranges: Vec<Option<DeferredRecord>>,
) -> Option<std::rc::Rc<crate::bytecode::EncodedRecords>> {
    ranges.iter().any(Option::is_some).then(|| {
        std::rc::Rc::new(crate::bytecode::EncodedRecords {
            bytes: encoded.clone(),
            atoms,
            ranges: ranges.into_boxed_slice(),
        })
    })
}

/// The tables after the function records: the sites, the closure tables and the table rooms.
fn read_site_tables(input: &mut BinaryReader<'_>, functions: usize) -> Result<SiteTables, String> {
    let cache_sites = input.u16()?;
    let method_sites = input.list(read_method_site)?;
    let method_arguments = input.u16s()?;
    let field_sites = input.list(read_field_site)?;
    let object_sites = input.list(|input| {
        Ok(ObjectSite {
            atoms: input.list(|input| input.atom())?.into(),
            prototype: crate::bytecode::LiteralPrototype::from_null(input.bool()?),
        })
    })?;
    let regexp_literal_sites = input.list(read_regexp_literal_site)?;
    let literal_templates = input.list(read_literal_template)?;
    let superinstructions = input.list(read_superinstruction)?;
    let (closure_reads, first_call_scopes) = read_closure_tables(input, functions)?;
    let chunk_room = read_chunk_room(input)?;
    let rewrite_room = if input.bool()? {
        Some([input.u32()? as usize, input.u32()? as usize])
    } else {
        None
    };
    Ok(SiteTables {
        cache_sites,
        method_sites,
        method_arguments,
        field_sites,
        object_sites,
        regexp_literal_sites,
        literal_templates,
        superinstructions,
        closure_reads,
        first_call_scopes,
        chunk_room,
        rewrite_room,
    })
}

fn read_method_site(input: &mut BinaryReader<'_>) -> Result<MethodSite, String> {
    Ok(MethodSite {
        atom: input.atom()?,
        cache: input.u16()?,
        argument_start: input.u32()?,
        argument_count: input.u16()?,
        receiver_path: input.optional_atom_pair()?.into(),
    })
}

fn read_field_site(input: &mut BinaryReader<'_>) -> Result<FieldSite, String> {
    Ok(FieldSite {
        base: FieldBase(input.u16()?),
        first: input.atom_pair()?,
        second: input.optional_atom_pair()?,
        sink: input.optional_atom_pair()?,
        sources: [
            field_source_word(input)?,
            field_source_word(input)?,
            field_source_word(input)?,
        ],
    })
}

fn read_regexp_literal_site(input: &mut BinaryReader<'_>) -> Result<RegExpLiteralSite, String> {
    Ok(RegExpLiteralSite {
        pattern_constant: input.u32()?,
        flags_constant: input.u32()?,
        receiver: input.bool()?,
    })
}

/// A literal template: its steps, each a tag and its operand.
fn read_literal_template(input: &mut BinaryReader<'_>) -> Result<Box<[LiteralStep]>, String> {
    Ok(input
        .list(|input| {
            let tag = input.u8()?;
            let operand = input.u32()?;
            Ok(match tag {
                LITERAL_STEP_CONSTANT => LiteralStep::Constant(operand),
                LITERAL_STEP_ARRAY => LiteralStep::Array(operand),
                LITERAL_STEP_OBJECT => LiteralStep::Object(operand),
                LITERAL_STEP_INT => LiteralStep::Int(operand.cast_signed()),
                LITERAL_STEP_JSON => LiteralStep::Json(operand),
                _ => return Err("invalid residual literal template step".into()),
            })
        })?
        .into_boxed_slice())
}

/// A superinstruction: its four instructions, which must be the pattern the compiler fuses.
fn read_superinstruction(input: &mut BinaryReader<'_>) -> Result<Superinstruction, String> {
    let mut code = [Instr::new(Op::Nop, 0, 0, 0, 0); SUPERINSTRUCTION_INSTRUCTIONS];
    for instruction in &mut code {
        let opcode = input.u16()?;
        if usize::from(opcode) >= Op::COUNT {
            return Err("invalid residual superinstruction opcode".into());
        }
        // SAFETY: same contiguous repr(u16) invariant as normal code.
        let op = unsafe { std::mem::transmute::<u16, Op>(opcode) };
        let (a, b, c) = (input.u16()?, input.u16()?, input.u16()?);
        *instruction = Instr::try_new(op, a, b, c, input.immediate(op, b)?)
            .ok_or_else(|| String::from("residual superinstruction exceeds packed domain"))?;
    }
    if code.map(|instruction| instruction.op())
        != [Op::MakeConstArray, Op::Binary, Op::Binary, Op::MakeObject2]
    {
        return Err("invalid residual superinstruction pattern".into());
    }
    Ok(Superinstruction::new(code))
}

/// The chunk room a first-call chunk appends into, when the program keeps one.
fn read_chunk_room(
    input: &mut BinaryReader<'_>,
) -> Result<Option<crate::bytecode::chunk_append::KeptChunkRoom>, String> {
    if !input.bool()? {
        return Ok(None);
    }
    let (mut spares, mut lengths) = ([0; CHUNK_TABLE_COUNT], [0; CHUNK_TABLE_COUNT]);
    for value in spares.iter_mut().chain(lengths.iter_mut()) {
        *value = input.u32()?;
    }
    let (site_capacity, direct_stubs, next_site) = (input.u16()?, input.bool()?, input.u16()?);
    let name_shared = input.list(|input| Ok((input.bool()?, input.atom()?, input.u16()?)))?;
    Ok(Some(crate::bytecode::chunk_append::KeptChunkRoom {
        spares,
        lengths,
        site_capacity,
        direct_stubs,
        next_site,
        name_shared,
    }))
}

/// Assembles a decoded program from its header, its tables and its function records.
#[rustfmt::skip]
fn assemble_program(
    head: Header,
    tables: SiteTables,
    records: ProgramRecords,
) -> crate::bytecode::ResidualProgram {
    crate::bytecode::ResidualProgram {
        specialized: head.specialized, kind: head.kind, module_requests: head.module_requests,
        module_imports: head.module_imports, module_link_plan: head.module_link_plan,
        declared_types: head.declared_types, source_name: head.source_name, source: head.source,
        atoms: head.atoms, constants: head.constants.into(), functions: records.functions.into(),
        cache_sites: tables.cache_sites.into(), method_sites: tables.method_sites.into(),
        method_arguments: tables.method_arguments.into(), field_sites: tables.field_sites.into(),
        object_sites: tables.object_sites.into(), regexp_literal_sites: tables.regexp_literal_sites.into(),
        literal_templates: tables.literal_templates.into(), superinstructions: tables.superinstructions.into(),
        rewrite_ranges: records.rewrite_ranges,
        replay: None,
        // A decoded program is a script or module: only a freshly compiled eval reads this.
        template_sites: 0,
        first_call_scopes: tables.first_call_scopes, encoded_records: records.encoded_records,
        validated: Default::default(), undefined_constant: Default::default(),
        load_encoding: Default::default(), closure_reads: tables.closure_reads, wasm_lazy: None,
    }
}

/// Reserves the rooms a load kept for its deferred rewrites and chunks, which the program appends
/// into as it would have into the load's.
fn restore_rooms(
    program: &mut crate::bytecode::ResidualProgram,
    rewrite_room: Option<[usize; 2]>,
    chunk_room: Option<&crate::bytecode::chunk_append::KeptChunkRoom>,
) {
    if let Some([fields, supers]) = rewrite_room {
        program.field_sites.reserve_unshared(fields);
        program.superinstructions.reserve_unshared(supers);
    }
    if let Some(room) = chunk_room {
        program.restore_chunk_room(room);
    }
}
