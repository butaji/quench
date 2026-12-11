//! The residual header a program encodes first: its dialect, kind, source, module tables, declared
//! types, atoms and constants, which a decoder reads in that order.

use super::*;

/// The parts of a program that its header holds: its dialect, kind, source, module tables,
/// declared types, atoms and constants.
pub(super) struct Header {
    pub(super) specialized: bool,
    pub(super) kind: crate::bytecode::ProgramKind,
    pub(super) key_rule: crate::bytecode::KeyRule,
    pub(super) source_name: String,
    pub(super) source: Option<crate::bytecode::ProgramSource>,
    pub(super) module_requests: Vec<ModuleRequest>,
    pub(super) module_imports: Vec<ModuleImportBinding>,
    pub(super) module_link_plan: Option<ModuleLinkPlan>,
    pub(super) declared_types: Option<Box<crate::bytecode::DeclaredTypes>>,
    pub(super) atoms: AtomTable,
    pub(super) constants: Vec<Constant>,
}

#[inline]
pub(super) fn read_magic_and_abi(input: &mut BinaryReader<'_>) -> Result<(), String> {
    input.magic(RESIDUAL_MAGIC)?;
    if input.u64()? != crate::bytecode::ResidualProgram::RUNTIME_ABI_FINGERPRINT {
        return Err("residual runtime ABI mismatch".into());
    }
    Ok(())
}

/// The header of a program: from its specialization mode to its constants.
pub(super) fn read_header(
    encoded: &crate::bytecode::KeptBytes,
    input: &mut BinaryReader<'_>,
    elided: &mut Option<crate::bytecode::SourceText>,
    read_atoms: &mut ReadAtoms<'_>,
) -> Result<Header, String> {
    let specialized = match input.u8()? {
        0 => false,
        1 => true,
        _ => return Err("invalid residual specialization mode".into()),
    };
    let kind = crate::bytecode::ProgramKind::from_binary_tag(input.u8()?)
        .ok_or_else(|| "invalid residual program kind".to_owned())?;
    let key_rule = crate::bytecode::KeyRule::from_binary_tag(input.u8()?)
        .ok_or_else(|| "invalid residual key rule".to_owned())?;
    let source_name = input.string()?;
    let text = read_source_text(encoded, input, elided)?;
    let source = read_program_source(input, text)?;
    let module_requests = read_module_requests(input)?;
    let module_imports = read_module_imports(input)?;
    let module_link_plan = read_module_link_plan(input)?;
    let declared_types = read_declared_types(input)?;
    let atoms = read_atom_table(input, read_atoms)?;
    let constants = read_constants(input)?;
    Ok(Header {
        specialized,
        kind,
        key_rule,
        source_name,
        source,
        module_requests,
        module_imports,
        module_link_plan,
        declared_types,
        atoms,
        constants,
    })
}

/// The source text an encoding holds: a view of its kept bytes, or the text it left out.
fn read_source_text(
    encoded: &crate::bytecode::KeptBytes,
    input: &mut BinaryReader<'_>,
    elided: &mut Option<crate::bytecode::SourceText>,
) -> Result<Option<crate::bytecode::SourceText>, String> {
    match input.u8()? {
        OPTIONAL_STRING_NONE => Ok(None),
        OPTIONAL_STRING_SOME => Ok(Some(kept_residual_text(encoded, input.str_ref()?)?)),
        OPTIONAL_STRING_ELIDED => Ok(Some(
            elided
                .take()
                .ok_or("residual source text is not supplied")?,
        )),
        _ => Err("invalid optional residual string".into()),
    }
}

/// A program's source: its text, and its dialect, offsets and call sites when they are kept.
fn read_program_source(
    input: &mut BinaryReader<'_>,
    text: Option<crate::bytecode::SourceText>,
) -> Result<Option<crate::bytecode::ProgramSource>, String> {
    let Some(text) = text else {
        return Ok(None);
    };
    Ok(Some(crate::bytecode::ProgramSource {
        text,
        typescript: input.bool()?,
        base: input.u32()?,
        line_offset: input.u32()?,
        column_offset: input.u32()?,
        call_sites: if input.bool()? {
            std::cell::OnceCell::from(std::sync::Arc::from(input.list(read_call_site)?))
        } else {
            Default::default()
        },
        layout: Default::default(),
    }))
}

/// One call site a diagnostic parsed: its offset, construct flag, callee and expression span.
fn read_call_site(
    input: &mut BinaryReader<'_>,
) -> Result<crate::bytecode::CallSiteDescription, String> {
    Ok(crate::bytecode::CallSiteDescription {
        offset: input.u32()?,
        construct: input.bool()?,
        callee: input.string()?,
        expression: if input.bool()? {
            Some(crate::bytecode::SourceSpan {
                start: input.u32()?,
                end: input.u32()?,
            })
        } else {
            None
        },
    })
}

fn read_module_imports(input: &mut BinaryReader<'_>) -> Result<Vec<ModuleImportBinding>, String> {
    input.list(|input| {
        let ModuleRequest {
            source,
            phase,
            module_type,
        } = read_module_request(input)?;
        let imported = match ModuleImportNameKind::from_binary_tag(input.u8()?)
            .ok_or_else(|| "invalid residual module import name".to_string())?
        {
            ModuleImportNameKind::Namespace => ModuleImportName::Namespace,
            ModuleImportNameKind::Named => ModuleImportName::Named(input.string()?),
        };
        let local = input.string()?;
        Ok(ModuleImportBinding {
            source,
            phase,
            module_type,
            imported,
            local,
        })
    })
}

/// The atom table, read under `read_atoms`: the program's own names, the count a snapshot shares,
/// or the names a compact or interned encoding maps to its reader's ids.
fn read_atom_table(
    input: &mut BinaryReader<'_>,
    read_atoms: &mut ReadAtoms<'_>,
) -> Result<AtomTable, String> {
    match read_atoms {
        ReadAtoms::Program => input.strings(),
        ReadAtoms::Shared(count) => {
            **count = input.u32()? as usize;
            Ok(AtomTable::default())
        }
        ReadAtoms::Interned(intern) => {
            let ids = read_interned_names(input, &mut **intern)?;
            input.atoms = Some(ids.into());
            Ok(AtomTable::default())
        }
        ReadAtoms::Compact(intern) => {
            let ids = read_compact_names(input, &mut **intern)?;
            input.atoms = Some(ids.into());
            Ok(AtomTable::default())
        }
    }
}

/// Each name of an interned table, one after another, as the reader's id for it.
fn read_interned_names(
    input: &mut BinaryReader<'_>,
    intern: &mut dyn FnMut(&str) -> u32,
) -> Result<Vec<u32>, String> {
    let count = input.u32()? as usize;
    let mut ids = Vec::with_capacity(count);
    for _ in 0..count {
        let len = input.u32()? as usize;
        let name = std::str::from_utf8(input.take(len)?).map_err(|_| "invalid residual string")?;
        ids.push(intern(name));
    }
    Ok(ids)
}

/// Each name of a compact table, whose lengths precede their text as one run (`encode.rs`).
fn read_compact_names(
    input: &mut BinaryReader<'_>,
    intern: &mut dyn FnMut(&str) -> u32,
) -> Result<Vec<u32>, String> {
    let count = input.u32()? as usize;
    let lengths = (0..count)
        .map(|_| input.u32().map(|len| len as usize))
        .collect::<Result<Vec<_>, _>>()?;
    let total = lengths
        .iter()
        .try_fold(0usize, |total, &len| total.checked_add(len));
    let text = std::str::from_utf8(input.take(total.ok_or("invalid residual string")?)?)
        .map_err(|_| "invalid residual string")?;
    let mut ids = Vec::with_capacity(count);
    let mut start = 0;
    for len in lengths {
        let name = text
            .get(start..start + len)
            .ok_or("invalid residual string")?;
        ids.push(intern(name));
        start += len;
    }
    Ok(ids)
}

fn read_constants(input: &mut BinaryReader<'_>) -> Result<Vec<Constant>, String> {
    input.list(read_constant)
}

/// One constant, by its tag: its wasm payloads, its values with a payload, or a keyword value.
fn read_constant(input: &mut BinaryReader<'_>) -> Result<Constant, String> {
    match input.u8()? {
        tag @ (WASM_BITS64_TAG | WASM_V128_TAG) => read_wasm_constant(input, tag),
        tag @ (CONSTANT_NUMBER | CONSTANT_STRING | CONSTANT_STRING_UNITS | CONSTANT_BIG_INT) => {
            read_payload_constant(input, tag)
        }
        CONSTANT_TRUE => Ok(Constant::Boolean(true)),
        CONSTANT_FALSE => Ok(Constant::Boolean(false)),
        CONSTANT_EXACT_INT64 => Ok(Constant::ExactInt64(input.u64()? as i64)),
        CONSTANT_FLOAT64 => Ok(Constant::Float64(f64::from_bits(input.u64()?))),
        CONSTANT_NULL => Ok(Constant::Null),
        CONSTANT_UNDEFINED => Ok(Constant::Undefined),
        _ => Err("invalid residual constant".into()),
    }
}

/// A wasm constant's payload: its 64 bits, or its 128-bit vector.
fn read_wasm_constant(input: &mut BinaryReader<'_>, tag: u8) -> Result<Constant, String> {
    if tag == WASM_BITS64_TAG {
        return Ok(Constant::WasmBits64(input.u64()?));
    }
    Ok(Constant::WasmV128(
        input.take(crate::wasm::V128_BYTES)?.try_into().unwrap(),
    ))
}

/// A constant that carries a number, string or big integer payload.
fn read_payload_constant(input: &mut BinaryReader<'_>, tag: u8) -> Result<Constant, String> {
    match tag {
        CONSTANT_NUMBER => Ok(Constant::Number(f64::from_bits(input.u64()?))),
        CONSTANT_STRING => Ok(Constant::String(input.string()?.into())),
        CONSTANT_STRING_UNITS => Ok(Constant::StringUnits(input.u16s()?.into())),
        _ => Ok(Constant::BigInt(Box::new(
            input
                .string()?
                .parse()
                .map_err(|_| "invalid residual BigInt constant")?,
        ))),
    }
}
