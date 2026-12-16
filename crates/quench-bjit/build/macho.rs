//! A minimal Mach-O 64-bit arm64 reader (Apple Silicon): the functions of the `__text` section,
//! each ending where the next symbol starts, and its ARM64 relocations mapped to hole classes.
//! Mach-O has no `MOVW` relocation, so a 64-bit value hole is a literal word
//! (`ARM64_RELOC_UNSIGNED`, 8 bytes) and a successor is `ARM64_RELOC_BRANCH26`; a conditional
//! branch to a hole has no relocation, so LLVM branches over an unconditional one.

use crate::bytes::{ObjectReloc, ObjectRow};
use quench_stencil_key::is_row_name;
use crate::class::{ABS64, BRANCH26};
use object::macho::{
    ARM64_RELOC_BRANCH26, ARM64_RELOC_UNSIGNED, CPU_TYPE_ARM64, N_SECT, Nlist64, RelocationInfo,
};
use object::macho::MachHeader64;
use object::read::macho::{MachOFile64, MachOSection, SymbolTable};
use std::borrow::Cow;
use object::{LittleEndian as LE, Object, ObjectSection};

/// The log2 byte width of a literal word in Mach-O.
const LENGTH_8_BYTES: u8 = 3;

fn class_of(row: &str, reloc: &RelocationInfo) -> u8 {
    assert!(
        reloc.r_extern,
        "stencil {row}: a relocation against a section"
    );
    match (reloc.r_type, reloc.r_pcrel, reloc.r_length) {
        (ARM64_RELOC_BRANCH26, true, _) => BRANCH26,
        (ARM64_RELOC_UNSIGNED, false, LENGTH_8_BYTES) => ABS64,
        _ => panic!("stencil {row}: unsupported ARM64 relocation {reloc:?}"),
    }
}

/// Local symbols also end the preceding row. Aliases at one address share
/// both the same extent and the same relocation list in object order.
pub fn rows(data: &[u8]) -> Vec<ObjectRow<'_>> {
    let file = MachOFile64::<LE>::parse(data).expect("a little-endian Mach-O 64 object");
    assert_eq!(file.macho_header().cputype.get(LE), CPU_TYPE_ARM64);
    let text = file.section_by_name("__text").expect("a __text section");
    let code = text.data().expect("Mach-O text bytes");
    let symbols = file.macho_symbol_table();
    let in_text = |s: &&Nlist64<LE>| {
        usize::from(s.n_sect) == text.index().0 && !s.n_type.is_stab() && s.n_type.typ() == N_SECT
    };
    let start_of = |s: &Nlist64<LE>| (s.n_value.get(LE) - text.address()) as usize;
    let functions = symbols.iter().filter(in_text);
    let mut starts: Vec<_> = functions.clone().map(start_of).collect();
    starts.sort_unstable();
    starts.dedup();
    let fields = relocs_by_row(&text, code.len(), &starts);
    let mut rows = Vec::new();
    for row in functions.filter(|s| s.n_type.is_ext()) {
        let name = macho_name(symbols, row);
        if !is_row_name(&name) {
            continue;
        }
        let start = start_of(row);
        let index = starts.binary_search(&start).expect("indexed text symbol");
        let end = starts.get(index + 1).copied().unwrap_or(code.len());
        let relocs = row_relocs(&name, &fields[index], start, symbols);
        rows.push(ObjectRow {
            name: name.into_owned(),
            code: &code[start..end],
            relocs,
        });
    }
    rows
}

/// The name of a Mach-O symbol, without its leading underscore.
fn macho_name<'data>(symbols: &SymbolTable<'data, MachHeader64<LE>>, symbol: &'data Nlist64<LE>) -> Cow<'data, str> {
    let bytes = symbols.symbol_name(LE, symbol).expect("Mach-O symbol name");
    String::from_utf8_lossy(bytes.strip_prefix(b"_").unwrap_or(bytes))
}

/// The relocations inside `__text`, each filed under the row (the entry of `starts`) it falls in.
fn relocs_by_row(text: &MachOSection<'_, '_, MachHeader64<LE>>, code_len: usize, starts: &[usize]) -> Vec<Vec<RelocationInfo>> {
    let mut fields = vec![Vec::new(); starts.len()];
    for r in text.macho_relocations().expect("Mach-O text relocations") {
        let info = r.info(LE);
        let address = info.r_address as usize;
        if address < code_len
            && let Some(index) = starts.partition_point(|&s| s <= address).checked_sub(1)
        {
            fields[index].push(info);
        }
    }
    fields
}

/// The hole relocations of one row, offsets relative to its start.
fn row_relocs<'data>(
    name: &str,
    infos: &[RelocationInfo],
    start: usize,
    symbols: &SymbolTable<'data, MachHeader64<LE>>,
) -> Vec<ObjectReloc<'data>> {
    infos
        .iter()
        .map(|r| ObjectReloc {
            offset: r.r_address as usize - start,
            class: class_of(name, r),
            symbol: macho_name(symbols, &symbols.symbols()[r.r_symbolnum as usize]),
            addend: 0,
        })
        .collect()
}
