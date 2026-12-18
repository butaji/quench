//! Remove offline symbol metadata only after the full unstripped link audit.
//! Compare actual runtime bytes, rather than relying on absent symbol names.

use object::{Object, ObjectSection, ObjectSegment};
use serde::Serialize;
use std::{fs, path::Path, process::Command};

const MACHO_LINKEDIT_SEGMENT: &[u8] = b"__LINKEDIT";

#[derive(Serialize)]
pub struct PayloadReduction {
    pub unstripped_bytes: u64,
    pub binary_bytes: u64,
    pub symbols_before: usize,
    pub symbols_after: usize,
    pub preserved_runtime_sections: usize,
    pub preserved_loader_records: usize,
}

pub fn remove_offline_symbols(executable: &Path) -> Result<PayloadReduction, String> {
    let before = fs::read(executable).map_err(|error| error.to_string())?;
    // Retain the exported interface for runtime-loaded code. Plain Mach-O
    // `strip` rewrites its export trie, even when code/data bytes stay intact.
    super::link::checked_output(
        Command::new("strip").args(["-S", "-x"]).arg(executable),
        "native symbol removal",
    )?;
    let after = fs::read(executable).map_err(|error| error.to_string())?;
    verify_runtime_payload(&before, &after)
}

#[derive(Debug, PartialEq, Eq)]
struct RuntimeSection<'a> {
    segment: Option<Vec<u8>>,
    name: &'a [u8],
    address: u64,
    size: u64,
    align: u64,
    flags: object::SectionFlags,
    data: &'a [u8],
}

#[derive(Debug, PartialEq, Eq)]
struct RuntimeSegment {
    name: Option<Vec<u8>>,
    address: u64,
    size: Option<u64>,
    align: u64,
    flags: object::SegmentFlags,
}

#[derive(Debug, PartialEq, Eq)]
enum LoaderRecord {
    Rebase,
    Bind,
    WeakBind,
    LazyBind,
    Export,
    FunctionStarts,
    DataInCode,
    ChainedFixups,
}

type LoaderPayload<'a> = Vec<(LoaderRecord, &'a [u8])>;

fn runtime_sections<'a>(file: &'a object::File<'a>) -> Result<Vec<RuntimeSection<'a>>, String> {
    file.sections()
        .filter_map(|section| {
            let included = match section.flags() {
                object::SectionFlags::Elf { sh_flags, .. } => {
                    sh_flags.contains(object::elf::SHF_ALLOC)
                }
                object::SectionFlags::MachO { flags, .. } => {
                    !flags.contains(object::macho::S_ATTR_DEBUG)
                }
                _ => {
                    return Some(Err(
                        "native payload verification requires ELF or Mach-O sections".into(),
                    ));
                }
            };
            included.then(|| {
                Ok(RuntimeSection {
                    segment: section
                        .segment_name_bytes()
                        .map_err(|error| error.to_string())?
                        .map(<[u8]>::to_vec),
                    name: section.name_bytes().map_err(|error| error.to_string())?,
                    address: section.address(),
                    size: section.size(),
                    align: section.align(),
                    flags: section.flags(),
                    data: section.data().map_err(|error| error.to_string())?,
                })
            })
        })
        .collect()
}

fn runtime_segments(file: &object::File<'_>) -> Result<Vec<RuntimeSegment>, String> {
    file.segments()
        .map(|segment| {
            let name = segment.name_bytes().map_err(|error| error.to_string())?;
            let linkedit = name == Some(MACHO_LINKEDIT_SEGMENT);
            let permissions = segment.permissions();
            if linkedit && (permissions.executable() || permissions.writable()) {
                return Err("native link-edit metadata segment is executable or writable".into());
            }
            Ok(RuntimeSegment {
                name: name.map(<[u8]>::to_vec),
                address: segment.address(),
                size: (!linkedit).then(|| segment.size()),
                align: segment.align(),
                flags: segment.flags(),
            })
        })
        .collect()
}

/// The records of a `LC_DYLD_INFO` command: the file ranges of its rebase, bind, weak and lazy
/// bind tables and its export trie, as (record, offset, size).
fn dyld_info_ranges<E: object::Endian>(
    info: &object::macho::DyldInfoCommand<E>,
    endian: E,
) -> [(LoaderRecord, u32, u32); 5] {
    [
        (
            LoaderRecord::Rebase,
            info.rebase_off.get(endian),
            info.rebase_size.get(endian),
        ),
        (
            LoaderRecord::Bind,
            info.bind_off.get(endian),
            info.bind_size.get(endian),
        ),
        (
            LoaderRecord::WeakBind,
            info.weak_bind_off.get(endian),
            info.weak_bind_size.get(endian),
        ),
        (
            LoaderRecord::LazyBind,
            info.lazy_bind_off.get(endian),
            info.lazy_bind_size.get(endian),
        ),
        (
            LoaderRecord::Export,
            info.export_off.get(endian),
            info.export_size.get(endian),
        ),
    ]
}

fn macho_loader_payload<'a, Mach: object::read::macho::MachHeader>(
    file: &object::read::macho::MachOFile<'a, Mach>,
) -> Result<LoaderPayload<'a>, String> {
    let endian = file.endian();
    let bytes = file.data();
    let range = |offset: u32, size: u32| -> Result<&'a [u8], String> {
        let start = usize::try_from(offset).map_err(|error| error.to_string())?;
        let end = start
            .checked_add(usize::try_from(size).map_err(|error| error.to_string())?)
            .ok_or("native loader payload range overflows")?;
        bytes
            .get(start..end)
            .ok_or_else(|| "native loader payload is outside its image".into())
    };
    let mut payload = Vec::new();
    let mut commands = file
        .macho_load_commands()
        .map_err(|error| error.to_string())?;
    while let Some(command) = commands.next().map_err(|error| error.to_string())? {
        if let Some(info) = command.dyld_info().map_err(|error| error.to_string())? {
            for (kind, offset, size) in dyld_info_ranges(info, endian) {
                payload.push((kind, range(offset, size)?));
            }
        }
        let kind = match command.cmd() {
            object::macho::LC_DYLD_EXPORTS_TRIE => LoaderRecord::Export,
            object::macho::LC_DYLD_CHAINED_FIXUPS => LoaderRecord::ChainedFixups,
            object::macho::LC_FUNCTION_STARTS => LoaderRecord::FunctionStarts,
            object::macho::LC_DATA_IN_CODE => LoaderRecord::DataInCode,
            _ => continue,
        };
        let info: &object::macho::LinkeditDataCommand<Mach::Endian> =
            command.data().map_err(|error| error.to_string())?;
        payload.push((
            kind,
            range(info.dataoff.get(endian), info.datasize.get(endian))?,
        ));
    }
    Ok(payload)
}

fn loader_payload<'a>(file: &object::File<'a>) -> Result<LoaderPayload<'a>, String> {
    match file {
        object::File::MachO32(file) => macho_loader_payload(file),
        object::File::MachO64(file) => macho_loader_payload(file),
        // ELF .dynamic/.dynsym/.dynstr and relocation tables have SHF_ALLOC and
        // are already compared byte for byte by runtime_sections.
        object::File::Elf32(_) | object::File::Elf64(_) => Ok(Vec::new()),
        _ => Err("native symbol removal supports ELF and Mach-O images".into()),
    }
}

fn verify_runtime_payload(before: &[u8], after: &[u8]) -> Result<PayloadReduction, String> {
    let original = object::File::parse(before).map_err(|error| error.to_string())?;
    let stripped = object::File::parse(after).map_err(|error| error.to_string())?;
    verify_image_identity(&original, &stripped)?;
    let sections = runtime_sections(&original)?;
    let loader = loader_payload(&original)?;
    let after_sections = runtime_sections(&stripped)?;
    verify_runtime_sections(&sections, &after_sections)?;
    if runtime_segments(&original)? != runtime_segments(&stripped)? {
        return Err(
            "symbol removal changed native runtime code, data or loader records: segment mappings"
                .into(),
        );
    }
    let after_loader = loader_payload(&stripped)?;
    verify_loader_records(&loader, &after_loader)?;
    if imported_symbols(&original)? != imported_symbols(&stripped)? {
        return Err("symbol removal changed native dynamic imports".into());
    }
    let symbols_before = original.symbols().count();
    let symbols_after = stripped.symbols().count();
    if after.len() > before.len() || symbols_after > symbols_before {
        return Err(format!(
            "symbol removal increased native image metadata ({} -> {} bytes, {symbols_before} -> {symbols_after} symbols)",
            before.len(),
            after.len()
        ));
    }
    Ok(PayloadReduction {
        unstripped_bytes: before.len() as u64,
        binary_bytes: after.len() as u64,
        symbols_before,
        symbols_after,
        preserved_runtime_sections: sections.len(),
        preserved_loader_records: loader.len(),
    })
}

/// Symbol removal keeps the image's format, architecture, byte order, entry and flags.
fn verify_image_identity(
    original: &object::File<'_>,
    stripped: &object::File<'_>,
) -> Result<(), String> {
    if (
        original.format(),
        original.architecture(),
        original.is_little_endian(),
        original.entry(),
        original.flags(),
    ) != (
        stripped.format(),
        stripped.architecture(),
        stripped.is_little_endian(),
        stripped.entry(),
        stripped.flags(),
    ) {
        return Err("symbol removal changed the native image identity or entry".into());
    }
    Ok(())
}

/// Symbol removal keeps every runtime section, with its layout and bytes, in order.
fn verify_runtime_sections<'a>(
    sections: &[RuntimeSection<'a>],
    after_sections: &[RuntimeSection<'a>],
) -> Result<(), String> {
    if sections.len() != after_sections.len() {
        return Err(
            "symbol removal changed native runtime code, data or loader records: section inventory"
                .into(),
        );
    }
    for (before, after) in sections.iter().zip(after_sections) {
        if before != after {
            return Err(format!(
                "symbol removal changed native runtime code, data or loader records: section {} (layout {}, bytes {})",
                String::from_utf8_lossy(before.name),
                (before.address, before.size, before.align, before.flags)
                    == (after.address, after.size, after.align, after.flags),
                before.data == after.data
            ));
        }
    }
    Ok(())
}

/// Symbol removal keeps every loader record, in order, with its bytes.
fn verify_loader_records<'a>(
    loader: &[(LoaderRecord, &'a [u8])],
    after_loader: &[(LoaderRecord, &'a [u8])],
) -> Result<(), String> {
    if loader.len() != after_loader.len() {
        return Err(format!(
            "symbol removal changed native runtime code, data or loader records: loader inventory {:?} -> {:?}",
            loader
                .iter()
                .map(|(kind, bytes)| (kind, bytes.len()))
                .collect::<Vec<_>>(),
            after_loader
                .iter()
                .map(|(kind, bytes)| (kind, bytes.len()))
                .collect::<Vec<_>>()
        ));
    }
    for (before, after) in loader.iter().zip(after_loader) {
        if before != after {
            return Err(format!(
                "symbol removal changed native runtime code, data or loader records: {:?} ({} -> {} bytes)",
                before.0,
                before.1.len(),
                after.1.len()
            ));
        }
    }
    Ok(())
}

/// The file's dynamic imports as (name, library) pairs, sorted.
fn imported_symbols(file: &object::File<'_>) -> Result<Vec<(Vec<u8>, Vec<u8>)>, String> {
    let mut imports: Vec<_> = file
        .imports()
        .map_err(|error| error.to_string())?
        .map(|import| {
            let import = import.map_err(|error| error.to_string())?;
            let name = import
                .name()
                .into_name()
                .ok_or_else(|| "native payload import identified by ordinal".to_string())?;
            Ok((name.to_vec(), import.library().to_vec()))
        })
        .collect::<Result<_, String>>()?;
    imports.sort();
    Ok(imports)
}

#[cfg(test)]
#[path = "payload/tests.rs"]
mod tests;
