//! A minimal ELF64 little-endian reader (x86-64 and AArch64 Linux): functions bounded by their symbol sizes,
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
use object::elf::{FileHeader64, Rela64, Sym64};
use object::read::SectionIndex;
use object::read::elf::{
    ElfFile64, RelocationSections, SectionHeader, SectionTable, Sym, SymbolTable,
};
use std::{borrow::Cow, ops::Range};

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

/// Index only sections containing rows. Aliases can share a complete extent.
pub fn visit_rows<'data>(data: &'data [u8], mut visit: impl for<'row> FnMut(ObjectRow<'data, 'row>)) {
    let file = ElfFile64::<LE>::parse(data).expect("an ELF64 little-endian object");
    let machine = file.elf_header().e_machine.get(LE);
    let sections = file.elf_section_table();
    let symbols = file.elf_symbol_table();
    assert!(!symbols.is_empty(), "a symbol table");
    let links = file.elf_relocation_sections();
    let mut indexed: Vec<Option<Text<'_>>> = (0..sections.len()).map(|_| None).collect();
    let mut relocs = Vec::new();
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
        let text = indexed[section.0].get_or_insert_with(|| Text::read(data, sections, links, section));
        text.visit_row(symbol, machine, name, symbols, &mut relocs, &mut visit);
    }
}

/// The name of an ELF symbol, lossily decoded.
fn elf_name<'data>(symbols: &SymbolTable<'data, FileHeader64<LE>>, symbol: &Sym64<LE>) -> Cow<'data, str> {
    String::from_utf8_lossy(symbols.symbol_name(LE, symbol).expect("ELF symbol name"))
}

/// Sorted once per text section, including any chained RELA tables.
struct Text<'data> {
    code: &'data [u8],
    fields: Cow<'data, [Rela64<LE>]>,
    cursor: usize,
}

impl<'data> Text<'data> {
    fn read(
        data: &'data [u8],
        sections: &SectionTable<'data, FileHeader64<LE>>,
        links: &RelocationSections,
        section: SectionIndex,
    ) -> Self {
        let code = sections.section(section).unwrap().data(LE, data).unwrap();
        let tables = std::iter::successors(links.get(section), |&at| links.get(at));
        Self::new(code, tables.map(|at| {
            sections.section(at).unwrap().rela(LE, data).unwrap()
                .expect("stencil relocations have explicit addends").0
        }))
    }

    /// The common single, ordered RELA table already is the index.
    /// Materialize only when concatenation or stable sorting requires it.
    fn new(code: &'data [u8], mut tables: impl Iterator<Item = &'data [Rela64<LE>]>) -> Self {
        let mut fields = Cow::Borrowed(tables.next().unwrap_or_default());
        for table in tables {
            fields.to_mut().extend_from_slice(table);
        }
        let offset = |entry: &Rela64<LE>| entry.r_offset.get(LE);
        if !fields.is_sorted_by_key(offset) {
            fields.to_mut().sort_by_key(offset);
        }
        Self { code, fields, cursor: 0 }
    }

    fn fields_in(&mut self, range: Range<usize>) -> impl ExactSizeIterator<Item = (usize, &Rela64<LE>)> {
        // Adjacent symbols usually start at the partition left by the
        // preceding row. Aliases and unordered symbols can move backwards.
        let before = |r: &Rela64<LE>| (r.r_offset.get(LE) as usize) < range.start;
        let first = if (self.cursor == 0 || before(&self.fields[self.cursor - 1]))
            && self.fields.get(self.cursor).is_none_or(|r| !before(r))
        {
            self.cursor
        } else {
            self.fields.partition_point(before)
        };
        let rest = &self.fields[first..];
        let mut count = 0;
        while count < rest.len() && (rest[count].r_offset.get(LE) as usize) < range.end {
            count += 1;
        }
        self.cursor = first + count;
        rest[..count].iter().map(move |r| (r.r_offset.get(LE) as usize - range.start, r))
    }

    fn visit_row<'row>(
        &mut self,
        symbol: &Sym64<LE>,
        machine: Machine,
        name: Cow<'data, str>,
        symbols: &SymbolTable<'data, FileHeader64<LE>>,
        relocs: &'row mut Vec<ObjectReloc<'data>>,
        visit: &mut impl FnMut(ObjectRow<'data, 'row>),
    ) {
        let start = usize::try_from(symbol.st_value(LE)).expect("ELF function offset");
        let len = if machine == EM_AARCH64 {
            assert_eq!(start, 0, "{name}: one function per section");
            self.code.len()
        } else {
            usize::try_from(symbol.st_size(LE)).expect("ELF function size")
        };
        assert!(len > 0 && len <= self.code.len().saturating_sub(start), "{name}: bad row extent");
        let range = start..start + len;
        relocs.clear();
        relocs.extend(self.fields_in(range.clone())
            .map(|(offset, entry)| ObjectReloc {
                offset,
                symbol: elf_name(symbols, &symbols.symbols()[entry.r_sym(LE, false) as usize]),
                class: class_of(machine, &name, entry.r_type(LE, false)),
                addend: entry.r_addend.get(LE),
            }));
        visit(ObjectRow { name: name.into_owned(), code: &self.code[range], relocs: relocs.as_slice() });
    }
}

#[cfg(test)]
fn entry(offset: u64) -> Rela64<LE> {
    Rela64 {
        r_offset: object::U64::new(LE, offset),
        r_info: object::U64::new(LE, 0),
        r_addend: object::I64::new(LE, 0),
    }
}

#[test]
fn adjacent_symbols_share_text_but_not_relocations() {
    let entries = [0, 8, 12, 16].map(entry);
    let mut text = Text::new(&[0; 24], std::iter::once(entries.as_slice()));
    assert!(matches!(text.fields, Cow::Borrowed(_)));
    let mut offsets = |span| text.fields_in(span).map(|(offset, _)| offset).collect::<Vec<_>>();
    assert_eq!(offsets(0..8), [0]);
    assert_eq!(offsets(8..16), [0, 4]);
    assert_eq!(offsets(16..24), [0]);
    assert_eq!(offsets(16..24), [0]);
    assert!(offsets(4..8).is_empty());
}

#[test]
fn unordered_and_chained_tables_keep_equal_offsets_in_source_order() {
    let first = [8, 4].map(entry);
    let mut second = [4, 0].map(entry);
    second[0].r_addend = object::I64::new(LE, 1);
    let mut text = Text::new(&[0; 12], [first.as_slice(), second.as_slice()].into_iter());
    let fields = text.fields_in(4..12)
        .map(|(at, field)| (at, field.r_addend.get(LE))).collect::<Vec<_>>();
    assert_eq!(fields, [(0, 0), (0, 1), (4, 0)]);
    let mut single = Text::new(&[0; 12], std::iter::once(first.as_slice()));
    assert_eq!(single.fields_in(0..8).next().unwrap().0, 4);
}
