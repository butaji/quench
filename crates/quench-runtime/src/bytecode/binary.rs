//! Residual programs as bytes: the encodings a program is written and read back from, in the
//! compile cache, in snapshots and as a file. Each section of an encoding has its own module.

/// A plain record's writer and reader, both generated from its fields in wire order. Each field's
/// kind names the call both sides make: an integer, `bool`, `atom` or `atom_pair` as the writer and
/// reader name it, `string` and `boxed` for a `String` and a `Box<str>` (both written as text), and
/// `receiver` for a `ReceiverPath`, written as its optional pair.
macro_rules! plain_record {
    (@write $out:ident $value:ident $field:ident string) => { $out.string(&$value.$field) };
    (@write $out:ident $value:ident $field:ident boxed) => { $out.string(&$value.$field) };
    (@write $out:ident $value:ident $field:ident receiver) => { $out.optional_atom_pair($value.$field.get()) };
    (@write $out:ident $value:ident $field:ident $kind:ident) => { $out.$kind($value.$field) };
    (@read $input:ident string) => { $input.string()? };
    (@read $input:ident boxed) => { $input.string()?.into_boxed_str() };
    (@read $input:ident receiver) => { $input.optional_atom_pair()?.into() };
    (@read $input:ident $kind:ident) => { $input.$kind()? };
    (
        $(#[$meta:meta])*
        $write:ident, $read:ident => $record:ident { $($field:ident: $kind:ident),* $(,)? }
    ) => {
        $(#[$meta])*
        pub(super) fn $write(out: &mut BinaryWriter, value: &$record) {
            $(plain_record!(@write out value $field $kind);)*
        }
        pub(super) fn $read(input: &mut BinaryReader<'_>) -> Result<$record, String> {
            Ok($record { $($field: plain_record!(@read input $kind)),* })
        }
    };
}

mod abi;
mod closure_tables;
mod declared;
mod decode;
mod encode;
mod function;
mod function_code;
mod function_read;
mod kind_flags;
mod header;
mod module;
mod plain;
mod reader;
mod registers;
mod record;
mod writer;

use crate::compile::Kept;
use quench_layout::leb128;
use super::rest_alias::{REST_ALIAS_BIT, UNALIASED_ARGUMENTS_BIT};
use super::{
    Atom, AtomTable, BindingSite, Constant, DeferredRecord, DispatchClass, EvalBinding,
    EvalBindingDeclaration, EvalBindingLocation, FactTables, FieldBase, FieldSite, Function,
    FunctionSlot, Handler, InitialRegister, Instr, LexicalBindingKind, LiteralStep, LocalRegister,
    MethodSite, ModuleImportBinding, ModuleImportName, ModuleImportNameKind, ModuleLinkPlan,
    ModuleReexport, ModuleReexportKind, ModuleRequest, ModuleRequestPhase, ObjectSite, Op,
    Register, RegExpLiteralSite, SourceOffset, Superinstruction, WideInstruction,
};
use closure_tables::{read_closure_tables, write_closure_tables};
use declared::{read_declared_types, write_declared_types};
use decode::{ReadAtoms, decode_program};
use encode::encode_program;
use function::{write_function, write_function_header};
use function_code::{Body, read_body};
use function_read::{read_function, read_function_header};
use header::{Header, read_header, read_magic_and_abi};
use module::{
    read_module_link_plan, read_module_request, read_module_requests, write_module_link_plan,
    write_module_requests, write_optional_string, write_request_header,
};
pub(super) use reader::BinaryReader;
use reader::field_source_word;
use record::{
    RecordRanges, StaticNames, append_to, enclosing_names_static, write_deferred_entry,
    write_record,
};
pub(super) use writer::BinaryWriter;
use writer::{AtomEncoding, CompactAtoms};

pub(crate) use record::{
    LoadEncoding, LoadRecords, PackedUnlowered, decode_deferred_function, pack_unlowered,
    packs_alike, unpack_unlowered,
};

/// The encoded kinds of `Handler::slot`: none, a frame local, or a register.
const THROWN_VALUE_DISCARDED: u8 = 0;
/// A function entry's flag for a deferred record encoded unlowered, its rewrites run (flag 0 is
/// the record in place, 1 a deferred record lowered).
const DEFERRED_UNLOWERED: u8 = 2;
/// A function entry's flag for a deferred record encoded unlowered and unrewritten: its rewrites
/// wait for its first read (`RewriteRanges::deferred`), which settles them before it lowers.
const DEFERRED_UNREWRITTEN: u8 = 3;
const THROWN_VALUE_IN_LOCAL: u8 = 1;
const THROWN_VALUE_IN_REGISTER: u8 = 2;

/// Encodes a function without an `undefined` register.
const NO_UNDEFINED_REGISTER: u16 = u16::MAX;
const RESIDUAL_MAGIC: &[u8; 8] = &[
    b'Q',
    b'U',
    b'E',
    b'N',
    b'C',
    b'H',
    RESIDUAL_MAGIC_TERMINATOR,
    super::ResidualProgram::FORMAT_VERSION,
];
const RESIDUAL_MAGIC_TERMINATOR: u8 = 0;
// Serialized absence of register parameters; no register file reaches it.
const NO_PARAMETER_REGISTERS: u16 = u16::MAX;
const WASM_BITS64_TAG: u8 = 8;
const WASM_V128_TAG: u8 = 9;
const EVAL_BINDING_LOCAL: u8 = 0;
const EVAL_BINDING_CAPTURE: u8 = 1;
const OPTIONAL_STRING_NONE: u8 = 0;
const OPTIONAL_STRING_SOME: u8 = 1;
/// A compact encoding's source text, which its reader supplies (`encode_compact_program`).
const OPTIONAL_STRING_ELIDED: u8 = 2;
const MODULE_LINK_PLAN_NONE: u8 = 0;
const MODULE_LINK_PLAN_SOME: u8 = 1;
const LITERAL_STEP_CONSTANT: u8 = 0;
const LITERAL_STEP_ARRAY: u8 = 1;
const LITERAL_STEP_OBJECT: u8 = 2;
const LITERAL_STEP_INT: u8 = 3;
const LITERAL_STEP_JSON: u8 = 4;

/// The bits a packed `u32` may span: as many whole LEB128 payloads as cover it.
const PACKED_MAX_BITS: usize = leb128::PAYLOAD_BITS as usize
    * (u32::BITS as usize).div_ceil(leb128::PAYLOAD_BITS as usize);
/// An unlowered record's buffer reserve, before its estimate per instruction.
const PACKED_RESERVE_BYTES: usize = 64;
const PACKED_BYTES_PER_RECORD: usize = 6;

/// The constant tags of a `Constant` in an encoding, which `encode.rs` writes and `decode.rs` reads.
const CONSTANT_NUMBER: u8 = 0;
const CONSTANT_STRING: u8 = 1;
const CONSTANT_TRUE: u8 = 2;
const CONSTANT_FALSE: u8 = 3;
const CONSTANT_NULL: u8 = 4;
const CONSTANT_UNDEFINED: u8 = 5;
const CONSTANT_BIG_INT: u8 = 6;
const CONSTANT_STRING_UNITS: u8 = 7;
const CONSTANT_EXACT_INT64: u8 = 10;
const CONSTANT_FLOAT64: u8 = 11;

/// The static atoms: every encoding names them by id, and writes no text for them.
const STATIC_COUNT: usize = crate::vm::static_atoms::COUNT;

/// The tables a first-call chunk appends to, each with its room and its length (`KeptChunkRoom`).
const CHUNK_TABLE_COUNT: usize = 9;
/// The instructions a superinstruction fuses.
const SUPERINSTRUCTION_INSTRUCTIONS: usize = 4;

pub(super) fn write_program(
    program: &super::ResidualProgram,
    path: &std::path::Path,
) -> Result<(), String> {
    crate::vm::freeze_call_sites(program);
    let (bytes, _) = encode_program(program, AtomEncoding::Program, SourceEncoding::Included);
    std::fs::write(path, bytes).map_err(|error| error.to_string())
}

/// A compact encoding of `program` for a compile cache, with the program's atom ids in the
/// order its table names them (`decode_compact_program` maps each name to its reader's id).
/// The source text is left out: whoever decodes it supplies the same text. Its reader, this
/// build, parses call sites for a diagnostic alone (each entry's had cost mandreel 14 MB).
pub(super) fn encode_compact_program(program: &super::ResidualProgram) -> (Vec<u8>, Vec<u32>) {
    let (bytes, order) = encode_program(
        program,
        AtomEncoding::Compact(Default::default()),
        SourceEncoding::External,
    );
    (sealed(bytes), order)
}

/// An entry program's cached form (`ResidualProgram::encode_trusted`): the lossless encoding
/// under the program's own atom ids, which seed the VM's, followed by its checksum.
#[cfg(any(test, feature = "test-support"))]
pub(super) fn encode_trusted_program(program: &super::ResidualProgram) -> Vec<u8> {
    // Call sites stay as they are: frozen here, they cost every run that writes its program a
    // second parse (with tokens, a parser of its own that no other path runs: P1 int_loop, cold
    // cache, 2026-11-29: about 68K Ir and 0.6 MB of peak RSS). A dynamic build that decodes the
    // program parses them on a diagnostic's first read (`call_printer::frozen_call_sites`).
    sealed(encode_program(program, AtomEncoding::Program, SourceEncoding::Included).0)
}

/// `bytes`, an encoding, followed by the checksum of its body: everything but the region of
/// deferred records, whose own checksums the body holds.
fn sealed(mut bytes: Vec<u8>) -> Vec<u8> {
    let body = region_start(&bytes).expect("an encoding ends with its region length");
    let checksum = compact_checksum(&bytes[..body]);
    bytes.extend_from_slice(&checksum.to_le_bytes());
    bytes
}

/// Where the region of deferred records starts in `encoding`, which ends with its length.
pub(super) fn region_start(encoding: &[u8]) -> Result<usize, String> {
    let length_at = encoding
        .len()
        .checked_sub(size_of::<u32>())
        .ok_or("truncated residual")?;
    let length = u32::from_le_bytes(encoding[length_at..].try_into().unwrap()) as usize;
    length_at
        .checked_sub(length)
        .ok_or_else(|| "residual region exceeds its encoding".into())
}

/// `encode_trusted_program`'s bytes, decoded once their checksum holds; the caller proves the
/// program valid, as this build's compiler output.
#[cfg(any(test, feature = "test-support"))]
pub(super) fn decode_trusted_program(
    bytes: super::KeptBytes,
) -> Result<super::ResidualProgram, String> {
    let encoding = sealed_encoding_length(bytes.as_ref().as_ref())?;
    decode_program(&bytes, encoding, ReadAtoms::Program, None)
}

/// `decode_trusted_program`, with each atom of the program's table named by `intern`'s id,
/// as a compact encoding's reader names them.
pub(super) fn decode_trusted_program_interned(
    bytes: super::KeptBytes,
    intern: &mut dyn FnMut(&str) -> u32,
) -> Result<super::ResidualProgram, String> {
    let encoding = sealed_encoding_length(bytes.as_ref().as_ref())?;
    decode_program(&bytes, encoding, ReadAtoms::Interned(intern), None)
}

/// The length of a sealed encoding without its checksum, when the checksum holds over its
/// body. The region of deferred records is left unread.
fn sealed_encoding_length(bytes: &[u8]) -> Result<usize, String> {
    let checksum_start = bytes
        .len()
        .checked_sub(size_of::<u64>())
        .ok_or("truncated residual")?;
    let (encoding, checksum) = bytes.split_at(checksum_start);
    let body = region_start(encoding)?;
    if u64::from_le_bytes(checksum.try_into().unwrap()) != compact_checksum(&encoding[..body]) {
        return Err("residual checksum mismatch".into());
    }
    Ok(checksum_start)
}

/// Ends a compile-cache entry that keeps its source text after its encoding
/// (`append_kept_source`).
const KEPT_SOURCE_MAGIC: u32 = u32::from_le_bytes(*b"QSRC");

/// The bytes after a kept source: its checksum, its length and `KEPT_SOURCE_MAGIC`.
const KEPT_SOURCE_TRAILER: usize = size_of::<u64>() + size_of::<u64>() + size_of::<u32>();

/// Appends `source` to a compile-cache entry after its encoding, so a program decoded from
/// the entry reads its source text in place (`super::split_kept_source`), as the host's
/// mapping the program keeps for its records, instead of holding a copy on the heap for its
/// whole run (V8-v7 RegExp: 118 KiB at its heap's peak).
pub(crate) fn append_kept_source(entry: &mut Vec<u8>, source: &str) {
    let _kept = Kept::begin();
    // Sized once: the entry lives as long as the program that reads its text, and `extend`
    // would grow it by doubling, leaving up to half of the source's size in spare capacity.
    entry.reserve_exact(source.len() + KEPT_SOURCE_TRAILER);
    entry.extend_from_slice(source.as_bytes());
    entry.extend_from_slice(&compact_checksum(source.as_bytes()).to_le_bytes());
    entry.extend_from_slice(&(source.len() as u64).to_le_bytes());
    entry.extend_from_slice(&KEPT_SOURCE_MAGIC.to_le_bytes());
}

/// Where an entry's kept source lies (`append_kept_source`), when it ends with one whose
/// checksum holds.
pub(super) fn kept_source_range(entry: &[u8]) -> Option<std::ops::Range<usize>> {
    let trailer = entry.len().checked_sub(KEPT_SOURCE_TRAILER)?;
    let (checksum, rest) = entry[trailer..].split_at(size_of::<u64>());
    let (length, magic) = rest.split_at(size_of::<u64>());
    if u32::from_le_bytes(magic.try_into().ok()?) != KEPT_SOURCE_MAGIC {
        return None;
    }
    let length = usize::try_from(u64::from_le_bytes(length.try_into().ok()?)).ok()?;
    let start = trailer.checked_sub(length)?;
    (u64::from_le_bytes(checksum.try_into().ok()?) == compact_checksum(&entry[start..trailer]))
        .then_some(start..trailer)
}

/// A cached encoding ends with this checksum of the bytes before it, which a decoder checks
/// before trusting them as the compiler output they encode (`sealed_encoding_length`), and each
/// deferred record ends its body entry with this checksum of the record.
fn compact_checksum(bytes: &[u8]) -> u64 {
    use std::hash::Hasher;
    let mut hasher = rustc_hash::FxHasher::default();
    hasher.write(bytes);
    hasher.finish()
}

pub(super) enum SourceEncoding {
    Included,
    External,
}

pub(super) fn read_program(path: &std::path::Path) -> Result<super::ResidualProgram, String> {
    let image = crate::snapshot::MappedImage::open(path).map_err(|error| error.to_string())?;
    // The decoder reads the encoding's head before its region of deferred records, which it
    // reads only as records are first decoded.
    image.will_need(0..region_start(image.as_ref())?);
    read_program_bytes(std::rc::Rc::new(image))
}

pub(super) fn read_program_bytes(
    bytes: super::KeptBytes,
) -> Result<super::ResidualProgram, String> {
    let length = bytes.as_ref().as_ref().len();
    let program = decode_program(&bytes, length, ReadAtoms::Program, None)?;
    program.validate()?;
    Ok(program)
}

/// Decodes `encode_compact_program`'s bytes, naming each atom by `intern`'s id for its text
/// and supplying `text` as the source, once their checksum shows they are what the encoder
/// wrote. The program's atom table is left empty for the caller, which owns the ids `intern`
/// returns.
pub(super) fn decode_compact_program(
    bytes: super::KeptBytes,
    intern: &mut dyn FnMut(&str) -> u32,
    text: super::SourceText,
) -> Result<super::ResidualProgram, String> {
    let encoding = sealed_encoding_length(bytes.as_ref().as_ref())?;
    decode_program(&bytes, encoding, ReadAtoms::Compact(intern), Some(text))
}

pub(super) fn encode_native_program(program: &super::ResidualProgram) -> Vec<u8> {
    crate::vm::freeze_call_sites(program);
    sealed(encode_program(program, AtomEncoding::Shared, SourceEncoding::Included).0)
}

/// A snapshot's encoding of `program` (`crate::snapshot`): the program's own atom ids, which
/// its VM's restored atom table keeps, and no source text, which the snapshot writes apart.
pub(super) fn encode_snapshot_program(program: &super::ResidualProgram) -> Vec<u8> {
    sealed(encode_program(program, AtomEncoding::Shared, SourceEncoding::External).0)
}

/// Checks that `bytes` are an `encode_snapshot_program` encoding whose checksum holds, as
/// decoding them would first.
pub(super) fn verify_snapshot_program(bytes: &[u8]) -> Result<(), String> {
    sealed_encoding_length(bytes).map(drop)
}

/// `encode_snapshot_program`'s bytes, with `text` as the source; the caller gives the program
/// its VM's atom table, as long as the returned count.
pub(super) fn decode_snapshot_program(
    bytes: super::KeptBytes,
    text: Option<super::SourceText>,
) -> Result<(super::ResidualProgram, usize), String> {
    let encoding = sealed_encoding_length(bytes.as_ref().as_ref())?;
    let mut atom_count = 0;
    let program = decode_program(&bytes, encoding, ReadAtoms::Shared(&mut atom_count), text)?;
    Ok((program, atom_count))
}

/// `text`, a string the encoding `encoded` holds, as a view of those kept bytes rather than a
/// copy of it: `text` lies within them, and the reader checked it is UTF-8.
fn kept_residual_text(encoded: &super::KeptBytes, text: &str) -> Result<super::SourceText, String> {
    let bytes: &[u8] = encoded.as_ref().as_ref();
    let base = bytes.as_ptr() as usize;
    let start = (text.as_ptr() as usize)
        .checked_sub(base)
        .ok_or("residual source text is outside its encoding")?;
    Ok(super::SourceText::Kept(super::KeptText {
        bytes: encoded.clone(),
        range: start..start + text.len(),
    }))
}

/// Where `write_function` writes a record's inferred name: after its parent and its name,
/// one u32 each.
const RECORD_INFERRED_NAME_AT: usize = 2 * size_of::<u32>();

/// The tag before a constant field's value: its payload-free kind, then the number's bits or
/// the string's atom where the kind carries one.
#[derive(Clone, Copy)]
enum ConstantFieldTag {
    Undefined,
    Null,
    False,
    True,
    Number,
    String,
}

binary_tags!(ConstantFieldTag {
    Undefined = 0,
    Null = 1,
    False = 2,
    True = 3,
    Number = 4,
    String = 5,
});

/// A lowered instruction's fixed-width record: four `u16` fields and a `u32` immediate.
const INSTRUCTION_FIELDS: usize = 4;
const INSTRUCTION_BYTES: usize = INSTRUCTION_FIELDS * size_of::<u16>() + size_of::<u32>();

/// The bytes a function record takes on average, which `encode_program` reserves for the body
/// up front. An estimate: a larger record grows the buffer as it always did.
const ESTIMATED_RECORD_BYTES: usize = 256;
