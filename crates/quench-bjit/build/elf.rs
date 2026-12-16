//! A minimal ELF64 little-endian reader (x86-64 and AArch64 Linux): one function per section,
//! `SHT_RELA` relocations, mapped to hole classes.

use crate::bytes::{ObjectReloc, ObjectRow};
use quench_stencil_key::is_row_name;
use crate::class::{ABS32, ABS64, BRANCH14, BRANCH19, BRANCH26, MOVW, REL32};
use object::LittleEndian as LE;
use object::elf::{
    EM_AARCH64, EM_X86_64, Machine, R_AARCH64_ABS64, R_AARCH64_CALL26, R_AARCH64_CONDBR19,
    R_AARCH64_JUMP26, R_AARCH64_MOVW_UABS_G0, R_AARCH64_MOVW_UABS_G0_NC, R_AARCH64_MOVW_UABS_G1,
    R_AARCH64_MOVW_UABS_G1_NC, R_AARCH64_MOVW_UABS_G2, R_AARCH64_MOVW_UABS_G2_NC,
    R_AARCH64_MOVW_UABS_G3, R_AARCH64_TSTBR14, R_X86_64_32, R_X86_64_32S, R_X86_64_64,
    R_X86_64_PC32, R_X86_64_PLT32, RelocationType, STB_GLOBAL, STT_FUNC,
};
use object::elf::{FileHeader64, Sym64};
use object::read::SectionIndex;
use object::read::elf::{
    ElfFile64, RelocationSections, SectionHeader, SectionTable, Sym, SymbolTable,
};
use std::borrow::Cow;

/// (relocation type, class) per machine.
const X86_64_CLASSES: [(RelocationType, u8); 5] = [
    (R_X86_64_64, ABS64),
    (R_X86_64_PC32, REL32),
    (R_X86_64_PLT32, REL32),
    (R_X86_64_32, ABS32),
    (R_X86_64_32S, ABS32),
];
/// `MOVW_UABS_G<n>` and `G<n>_NC` patch group n of a 64-bit value; `CONDBR19` and `TSTBR14` are the
/// conditional and test branches a `become` through a hole may lower to.
const AARCH64_CLASSES: [(RelocationType, u8); 12] = [
    (R_AARCH64_ABS64, ABS64),
    (R_AARCH64_JUMP26, BRANCH26),
    (R_AARCH64_CALL26, BRANCH26),
    (R_AARCH64_CONDBR19, BRANCH19),
    (R_AARCH64_TSTBR14, BRANCH14),
    (R_AARCH64_MOVW_UABS_G0, MOVW),
    (R_AARCH64_MOVW_UABS_G0_NC, MOVW),
    (R_AARCH64_MOVW_UABS_G1, MOVW + 1),
    (R_AARCH64_MOVW_UABS_G1_NC, MOVW + 1),
    (R_AARCH64_MOVW_UABS_G2, MOVW + 2),
    (R_AARCH64_MOVW_UABS_G2_NC, MOVW + 2),
    (R_AARCH64_MOVW_UABS_G3, MOVW + 3),
];

/// The hole class of relocation type `kind` on `machine`.
fn class_of(machine: Machine, row: &str, kind: RelocationType) -> u8 {
    let table: &[(RelocationType, u8)] = match machine {
        EM_X86_64 => &X86_64_CLASSES,
        EM_AARCH64 => &AARCH64_CLASSES,
        other => panic!("ELF machine {}", other.0),
    };
    table
        .iter()
        .find(|(k, _)| *k == kind)
        .unwrap_or_else(|| panic!("stencil {row}: relocation kind {}", kind.0))
        .1
}

/// Follow the ELF reader's section index once per row. Multiple RELA sections
/// targeting the same function form a chain in file order.
pub fn rows(data: &[u8]) -> Vec<ObjectRow<'_>> {
    let file = ElfFile64::<LE>::parse(data).expect("an ELF64 little-endian object");
    let machine = file.elf_header().e_machine.get(LE);
    let sections = file.elf_section_table();
    let symbols = file.elf_symbol_table();
    assert!(!symbols.is_empty(), "a symbol table");
    let links = file.elf_relocation_sections();
    let mut rows = Vec::new();
    for (index, symbol) in symbols.enumerate() {
        if symbol.st_type() != STT_FUNC || symbol.st_bind() != STB_GLOBAL {
            continue;
        }
        let Some(section) = symbols
            .symbol_section(LE, symbol, index)
            .expect("ELF section")
        else {
            continue;
        };
        let name = elf_name(symbols, symbol);
        if !is_row_name(&name) {
            continue;
        }
        assert_eq!(symbol.st_value(LE), 0, "{name}: one function per section");
        let code = sections.section(section).unwrap().data(LE, data).unwrap();
        let relocs = relocations(data, machine, &name, symbols, sections, links, section);
        rows.push(ObjectRow {
            name: name.into_owned(),
            code,
            relocs,
        });
    }
    rows
}

/// The name of an ELF symbol, lossily decoded.
fn elf_name<'data>(symbols: &SymbolTable<'data, FileHeader64<LE>>, symbol: &Sym64<LE>) -> Cow<'data, str> {
    String::from_utf8_lossy(symbols.symbol_name(LE, symbol).expect("ELF symbol name"))
}

/// The relocations of a row's section and of every RELA section chained after it.
fn relocations<'data>(
    data: &'data [u8],
    machine: Machine,
    name: &str,
    symbols: &SymbolTable<'data, FileHeader64<LE>>,
    sections: &SectionTable<'data, FileHeader64<LE>>,
    links: &RelocationSections,
    section: SectionIndex,
) -> Vec<ObjectReloc<'data>> {
    let mut relocs = Vec::new();
    let mut at = section;
    while let Some(next) = links.get(at) {
        at = next;
        let (entries, _) = sections
            .section(at)
            .unwrap()
            .rela(LE, data)
            .unwrap()
            .expect("stencil relocations have explicit addends");
        relocs.extend(entries.iter().map(|entry| ObjectReloc {
            offset: entry.r_offset.get(LE) as usize,
            symbol: elf_name(symbols, &symbols.symbols()[entry.r_sym(LE, false) as usize]),
            class: class_of(machine, name, entry.r_type(LE, false)),
            addend: entry.r_addend.get(LE),
        }));
    }
    relocs
}
