//! A program's encoding, written in the order `decode_program` reads it: the header, the constants,
//! the function records with their region of deferred records, the site tables, the closure
//! tables, the table rooms, and the atom table.

use super::*;

/// The function a program runs first, whose record a decoder always decodes.
const ROOT_FUNCTION: usize = 0;

/// The records a program's encoding writes as it goes: the region of deferred records, each load
/// record's place in it, and whether names resolve statically in each function encoded so far.
pub(super) struct RecordSink {
    region: Vec<u8>,
    load_records: RecordRanges,
    static_names: StaticNames,
}

pub(super) fn encode_program(
    program: &crate::bytecode::ResidualProgram,
    atoms: AtomEncoding,
    source_encoding: SourceEncoding,
) -> (Vec<u8>, Vec<u32>) {
    let mut header = write_program_header(program, source_encoding);
    let mut out = BinaryWriter::with_atoms(atoms);
    out.bytes
        .reserve(program.functions.len() * ESTIMATED_RECORD_BYTES);
    write_constants(&mut out, program);
    let region = write_function_records(&mut out, program);
    write_site_tables(&mut out, program);
    write_closure_tables(&mut out, program);
    write_chunk_room(&mut out, program);
    write_rewrite_room(&mut out, program);
    let order = write_atom_table(&mut header, program, out.atoms);
    header.bytes.extend_from_slice(&out.bytes);
    header.bytes.extend_from_slice(&region);
    header.u32(u32::try_from(region.len()).expect("deferred records fit u32 bytes"));
    (header.bytes, order)
}

/// The program's header: its magic, runtime ABI, specialization, kind, source, module tables and
/// declared types. Its names are written in the program's own table order, after the body.
fn write_program_header(
    program: &crate::bytecode::ResidualProgram,
    source_encoding: SourceEncoding,
) -> BinaryWriter {
    let mut out = BinaryWriter::new();
    out.bytes.extend_from_slice(RESIDUAL_MAGIC);
    out.u64(crate::bytecode::ResidualProgram::RUNTIME_ABI_FINGERPRINT);
    out.u8(u8::from(program.specialized));
    out.u8(program.kind.binary_tag());
    out.string(&program.source_name);
    match &program.source {
        Some(_) if matches!(source_encoding, SourceEncoding::External) => {
            out.u8(OPTIONAL_STRING_ELIDED)
        }
        source => {
            write_optional_string(&mut out, source.as_ref().map(|source| source.text.as_ref()))
        }
    }
    if let Some(source) = &program.source {
        write_source_details(&mut out, source);
    }
    write_module_requests(&mut out, &program.module_requests);
    write_module_imports(&mut out, program);
    write_module_link_plan(&mut out, program.module_link_plan.as_ref());
    write_declared_types(&mut out, program.declared_types.as_deref());
    out
}

/// A program's source details: its dialect, offsets and the call sites its text holds, when a
/// diagnostic has parsed them.
fn write_source_details(out: &mut BinaryWriter, source: &crate::bytecode::ProgramSource) {
    out.bool(source.typescript);
    out.u32(source.base);
    out.u32(source.line_offset);
    out.u32(source.column_offset);
    out.bool(source.call_sites.get().is_some());
    if let Some(sites) = source.call_sites.get() {
        out.u32(sites.len() as u32);
        for site in sites.iter() {
            out.u32(site.offset);
            out.bool(site.construct);
            out.string(&site.callee);
            out.bool(site.expression.is_some());
            if let Some(span) = site.expression {
                out.u32(span.start);
                out.u32(span.end);
            }
        }
    }
}

/// The program's module imports: each request's header, then its imported name and local name.
fn write_module_imports(out: &mut BinaryWriter, program: &crate::bytecode::ResidualProgram) {
    out.u32(program.module_imports.len() as u32);
    for import in &program.module_imports {
        write_request_header(
            out,
            &import.source,
            import.phase,
            import.module_type.as_deref(),
        );
        match &import.imported {
            ModuleImportName::Namespace => out.u8(import.imported.binary_tag()),
            ModuleImportName::Named(name) => {
                out.u8(import.imported.binary_tag());
                out.string(name);
            }
        }
        out.string(&import.local);
    }
}

/// The program's constants, each as its tag and its value.
fn write_constants(out: &mut BinaryWriter, program: &crate::bytecode::ResidualProgram) {
    out.u32(program.constants.len() as u32);
    for value in &program.constants {
        write_constant(out, value);
    }
}

/// One constant: its tag, then its payload.
fn write_constant(out: &mut BinaryWriter, value: &Constant) {
    match value {
        Constant::WasmV128(bits) => {
            out.u8(WASM_V128_TAG);
            out.bytes.extend_from_slice(bits);
        }
        Constant::WasmBits64(bits) => {
            out.u8(WASM_BITS64_TAG);
            out.u64(*bits);
        }
        Constant::Number(value) => {
            out.u8(CONSTANT_NUMBER);
            out.u64(value.to_bits());
        }
        Constant::String(value) => {
            out.u8(CONSTANT_STRING);
            out.string(value);
        }
        Constant::StringUnits(value) => {
            out.u8(CONSTANT_STRING_UNITS);
            out.u16s(value);
        }
        Constant::BigInt(value) => {
            out.u8(CONSTANT_BIG_INT);
            out.string(&value.to_string());
        }
        Constant::Boolean(value) => out.u8(if *value {
            CONSTANT_TRUE
        } else {
            CONSTANT_FALSE
        }),
        Constant::Null => out.u8(CONSTANT_NULL),
        Constant::Undefined => out.u8(CONSTANT_UNDEFINED),
    }
}

/// The function records: the body's entry for each, and the records themselves, which every
/// record but the root's writes to the region after the body. Returns that region.
fn write_function_records(
    out: &mut BinaryWriter,
    program: &crate::bytecode::ResidualProgram,
) -> Vec<u8> {
    let (region, load_records) = adopt_load_records(out, program);
    let mut sink = RecordSink {
        region,
        load_records,
        static_names: StaticNames::default(),
    };
    out.u32(program.functions.len() as u32);
    for (index, function) in program.functions.iter().enumerate() {
        let names_static = write_function_entry(out, program, index, function, &mut sink);
        sink.static_names.push(names_static);
    }
    sink.region
}

/// Takes the records a load encoded as it finished its functions: the compact atom table they
/// are under becomes the body's, and their region starts the program's region.
fn adopt_load_records(
    out: &mut BinaryWriter,
    program: &crate::bytecode::ResidualProgram,
) -> (Vec<u8>, RecordRanges) {
    let mut region = Vec::new();
    let mut load_records = RecordRanges::default();
    if let AtomEncoding::Compact(compact) = &mut out.atoms
        && let Some(load) = program.load_encoding.take()
    {
        let LoadEncoding { out: load, records } = *load;
        let AtomEncoding::Compact(atoms) = load.atoms else {
            unreachable!("a load encodes records under compact atom ids")
        };
        *compact = atoms;
        region = load.bytes;
        load_records = records;
    }
    (region, load_records)
}

/// One function's entry in the body: its flag, its header, and its record, which is written in
/// place for the root, and to the region for every other function. Returns whether names resolve
/// statically in it.
fn write_function_entry(
    out: &mut BinaryWriter,
    program: &crate::bytecode::ResidualProgram,
    index: usize,
    function: &crate::bytecode::FunctionSlot,
    sink: &mut RecordSink,
) -> bool {
    let deferred = index != ROOT_FUNCTION;
    let unlowered = unlowered_record(index, function, &sink.load_records);
    let lowered_later = unlowered.is_some()
        || LOAD_RECORDS_UNLOWERED && sink.load_records.contains(index as u32);
    out.u8(entry_tag(deferred, lowered_later, program.rewrite_ranges.defers(index)));
    write_function_header(out, &function.header());
    if let Some(record) = unlowered {
        return write_unlowered_entry(out, program, &record, sink);
    }
    match sink.load_records.get(index as u32).cloned() {
        Some(range) => write_loaded_entry(
            out,
            program,
            (index, function),
            range.start as usize..range.end as usize,
            sink,
        ),
        None if deferred => write_deferred_entry_record(out, program, index, sink),
        None => write_root_record(out, program, index, &sink.static_names),
    }
}

/// The entry tag: root, lowered deferred record, or one its first read lowers (and rewrites).
fn entry_tag(deferred: bool, lowered_later: bool, rewrites_pending: bool) -> u8 {
    match (deferred, lowered_later, rewrites_pending) {
        (false, _, _) => 0,
        (true, false, _) => 1,
        (true, true, false) => DEFERRED_UNLOWERED,
        (true, true, true) => DEFERRED_UNREWRITTEN,
    }
}

/// The unlowered record of function `index`, when it is encoded so: a function that no load
/// encoded, of a dynamic execution, whose record is not yet lowered.
fn unlowered_record(
    index: usize,
    function: &crate::bytecode::FunctionSlot,
    load_records: &RecordRanges,
) -> Option<crate::bytecode::Function> {
    (index != ROOT_FUNCTION
        && crate::DYNAMIC_EXECUTION_ENABLED
        && !load_records.contains(index as u32)
        && function.record.get().is_none())
    .then(|| {
        function
            .unlowered
            .with(|unlowered| unlowered.map(|unlowered| unlowered.function(function.header())))
    })
    .flatten()
}

/// An unlowered record, which its first read lowers: its own names settle against its enclosing
/// functions, and it writes its rewrites unrun.
fn write_unlowered_entry(
    out: &mut BinaryWriter,
    program: &crate::bytecode::ResidualProgram,
    record: &crate::bytecode::Function,
    sink: &mut RecordSink,
) -> bool {
    let enclosing = enclosing_names_static(program, &sink.static_names, record.parent);
    let names_static = record.own_names_resolve_statically(program) && enclosing;
    out.unlowered = true;
    let span = append_to(out, &mut sink.region, |out| {
        write_function(out, record, &program.superinstructions, 0)
    });
    out.unlowered = false;
    write_deferred_entry(out, &sink.region, span);
    names_static
}

/// A function a load encoded as it finished it: its record is already in the region, and only its
/// static-name fact is settled against its enclosing functions.
fn write_loaded_entry(
    out: &mut BinaryWriter,
    program: &crate::bytecode::ResidualProgram,
    (index, function): (usize, &crate::bytecode::FunctionSlot),
    record: std::ops::Range<usize>,
    sink: &mut RecordSink,
) -> bool {
    debug_assert!(index != ROOT_FUNCTION, "a load never releases its root");
    let enclosing = enclosing_names_static(program, &sink.static_names, function.header().parent);
    // An unlowered record derives its facts once its first read lowers it.
    let names_static = if LOAD_RECORDS_UNLOWERED {
        sink.load_records.own_names_static(index as u32) && enclosing
    } else {
        settle_static_name_scope(&mut sink.region[record.clone()], enclosing)
    };
    write_deferred_entry(out, &sink.region, record);
    names_static
}

/// A deferred function encoded now: its record appends to the region.
fn write_deferred_entry_record(
    out: &mut BinaryWriter,
    program: &crate::bytecode::ResidualProgram,
    index: usize,
    sink: &mut RecordSink,
) -> bool {
    let mut names_static = false;
    let span = append_to(out, &mut sink.region, |out| {
        names_static = write_record(program, index, &sink.static_names, out);
    });
    write_deferred_entry(out, &sink.region, span);
    names_static
}

/// The root function's record, written in place after its length, which is backpatched once the
/// record is written.
fn write_root_record(
    out: &mut BinaryWriter,
    program: &crate::bytecode::ResidualProgram,
    index: usize,
    static_names: &StaticNames,
) -> bool {
    let length_at = out.bytes.len();
    out.u32(0);
    let names_static = write_record(program, index, static_names, out);
    let length = u32::try_from(out.bytes.len() - length_at - size_of::<u32>())
        .expect("a function record fits u32 bytes");
    out.bytes[length_at..length_at + size_of::<u32>()].copy_from_slice(&length.to_le_bytes());
    names_static
}

/// The site tables: the cache sites, method sites and their arguments, field and object sites,
/// regexp literal sites, literal templates and superinstructions.
fn write_site_tables(out: &mut BinaryWriter, program: &crate::bytecode::ResidualProgram) {
    out.u16(program.cache_sites.get());
    write_method_sites(out, program);
    out.u16s(&program.method_arguments);
    write_field_sites(out, program);
    write_object_sites(out, program);
    write_regexp_literal_sites(out, program);
    write_literal_templates(out, program);
    write_superinstructions(out, program);
}

fn write_method_sites(out: &mut BinaryWriter, program: &crate::bytecode::ResidualProgram) {
    out.u32(program.method_sites.len() as u32);
    for site in &program.method_sites {
        out.atom(site.atom);
        out.u16(site.cache);
        out.u32(site.argument_start);
        out.u16(site.argument_count);
        out.optional_atom_pair(site.receiver_path.get());
    }
}

fn write_field_sites(out: &mut BinaryWriter, program: &crate::bytecode::ResidualProgram) {
    out.u32(program.field_sites.len() as u32);
    for site in &program.field_sites {
        out.u16(site.base.0);
        out.atom_pair(site.first);
        out.optional_atom_pair(site.second);
        out.optional_atom_pair(site.sink);
        for source in site.source_offsets() {
            out.u8(source.is_some() as u8);
            if let Some(offset) = source {
                out.u32(offset);
            }
        }
    }
}

fn write_object_sites(out: &mut BinaryWriter, program: &crate::bytecode::ResidualProgram) {
    out.u32(program.object_sites.len() as u32);
    for site in &program.object_sites {
        out.u32(site.atoms.len() as u32);
        for atom in &site.atoms {
            out.atom(*atom);
        }
    }
}

fn write_regexp_literal_sites(out: &mut BinaryWriter, program: &crate::bytecode::ResidualProgram) {
    out.u32(program.regexp_literal_sites.len() as u32);
    for site in &program.regexp_literal_sites {
        out.u32(site.pattern_constant);
        out.u32(site.flags_constant);
        out.bool(site.receiver);
    }
}

/// The literal templates, each a list of steps: a tag and its operand.
fn write_literal_templates(out: &mut BinaryWriter, program: &crate::bytecode::ResidualProgram) {
    out.u32(program.literal_templates.len() as u32);
    for template in &program.literal_templates {
        out.u32(template.len() as u32);
        for step in template {
            let (tag, operand) = match *step {
                LiteralStep::Constant(index) => (LITERAL_STEP_CONSTANT, index),
                LiteralStep::Array(count) => (LITERAL_STEP_ARRAY, count),
                LiteralStep::Object(site) => (LITERAL_STEP_OBJECT, site),
                LiteralStep::Int(value) => (LITERAL_STEP_INT, value.cast_unsigned()),
                LiteralStep::Json(start) => (LITERAL_STEP_JSON, start),
            };
            out.u8(tag);
            out.u32(operand);
        }
    }
}

fn write_superinstructions(out: &mut BinaryWriter, program: &crate::bytecode::ResidualProgram) {
    out.u32(program.superinstructions.len() as u32);
    for site in &program.superinstructions {
        for instruction in site.wide {
            out.instruction(
                instruction.op(),
                instruction.a(),
                instruction.b(),
                instruction.c(),
                instruction.imm(),
            );
        }
    }
}

/// The room a first-call chunk's sites append into, or none when the program keeps none.
fn write_chunk_room(out: &mut BinaryWriter, program: &crate::bytecode::ResidualProgram) {
    match program.kept_chunk_room() {
        Some(room) => {
            out.bool(true);
            for value in room.spares.into_iter().chain(room.lengths) {
                out.u32(value);
            }
            out.u16(room.site_capacity);
            out.bool(room.direct_stubs);
            out.u16(room.next_site);
            out.u32(room.name_shared.len() as u32);
            for (store, atom, site) in room.name_shared {
                out.bool(store);
                out.atom(atom);
                out.u16(site);
            }
        }
        None => out.bool(false),
    }
}

/// The room that deferred rewrites append their sites into: the program's table headroom at
/// the end of its load (`ResidualProgram::finish`), which a decoder restores, so a first read
/// of a deferred record appends as the load's own would have had room to. Only a program that
/// defers any keeps it; its flag says whether the decoder restores the room.
fn write_rewrite_room(out: &mut BinaryWriter, program: &crate::bytecode::ResidualProgram) {
    out.bool(program.rewrite_ranges.kept_pending);
    if program.rewrite_ranges.kept_pending {
        for spare in [
            program.field_sites.spare(),
            program.superinstructions.spare(),
        ] {
            out.u32(u32::try_from(spare).expect("table headroom fits u32"));
        }
    }
}

/// The atom table: its names' lengths and text as one run for a compact encoding, or its
/// count alone for a shared one. Returns the atoms a compact encoding names in order.
fn write_atom_table(
    header: &mut BinaryWriter,
    program: &crate::bytecode::ResidualProgram,
    atoms: AtomEncoding,
) -> Vec<u32> {
    match atoms {
        AtomEncoding::Program => {
            header.strings(&program.atoms);
            Vec::new()
        }
        AtomEncoding::Compact(compact) => {
            // The names' lengths, then their text as one run, which the reader validates as
            // UTF-8 at once instead of name by name.
            header.u32(compact.order.len() as u32);
            for &atom in &compact.order {
                header.u32(program.atoms[atom as usize].len() as u32);
            }
            for &atom in &compact.order {
                header
                    .bytes
                    .extend_from_slice(program.atoms[atom as usize].as_bytes());
            }
            compact.order
        }
        AtomEncoding::Shared => {
            header.u32(program.atoms.len() as u32);
            Vec::new()
        }
    }
}
