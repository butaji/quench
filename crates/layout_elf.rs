//! A minimal ELF64 little-endian reader for the layout projector: the section headers, the
//! symbol table and the RELA records of a pre-linked executable (`-Wl,--emit-relocs`). It reads
//! only what the projection needs and reports any malformed record as an error.

pub const SHT_SYMTAB: u32 = 2;
pub const SHT_RELA: u32 = 4;
pub const SHF_ALLOC: u64 = 2;
pub const SHN_LORESERVE: u16 = 0xff00;
pub const STT_SECTION: u8 = 3;
/// A function symbol, for the tests that name one.
#[cfg(test)]
pub const STT_FUNC: u8 = 2;
pub const R_X86_64_PC32: u32 = 2;
pub const R_X86_64_PLT32: u32 = 4;
pub const R_X86_64_PC64: u32 = 24;
pub const R_X86_64_GOTPCREL: u32 = 9;
pub const R_X86_64_GOTPCRELX: u32 = 41;
pub const R_X86_64_REX_GOTPCRELX: u32 = 42;

const ELF_MAGIC: &[u8] = b"\x7fELF";
const EI_CLASS: usize = 4;
const EI_DATA: usize = 5;
const ELF_CLASS_64: u8 = 2;
const ELF_DATA_LSB: u8 = 1;
const SECTION_HEADER_BYTES: usize = 64;
const SYMBOL_BYTES: usize = 24;
const RELA_BYTES: usize = 24;
const SYMBOL_TYPE_MASK: u8 = 0xf;

/// Offsets in the ELF file header, and in a section header or symbol record.
const E_SHOFF: usize = 0x28;
const E_SHENTSIZE: usize = 0x3a;
const E_SHNUM: usize = 0x3c;
const E_SHSTRNDX: usize = 0x3e;
const SH_NAME: usize = 0;
const SH_TYPE: usize = 4;
const SH_FLAGS: usize = 8;
const SH_ADDR: usize = 16;
const SH_OFFSET: usize = 24;
const SH_SIZE: usize = 32;
const SH_LINK: usize = 40;
const SH_INFO: usize = 44;
const SH_ENTSIZE: usize = 56;
const ST_NAME: usize = 0;
const ST_INFO: usize = 4;
const ST_SHNDX: usize = 6;
const ST_VALUE: usize = 8;
const RELA_OFFSET: usize = 0;
const RELA_INFO: usize = 8;
const RELA_ADDEND: usize = 16;
/// The symbol index is the high half of a RELA record's info word.
const RELA_SYMBOL_SHIFT: u32 = 32;

#[derive(Debug, Clone)]
pub struct Section {
    pub name: String,
    pub kind: u32,
    pub flags: u64,
    pub addr: u64,
    pub offset: u64,
    pub size: u64,
    pub link: u32,
    pub info: u32,
    pub entsize: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Symbol {
    pub name: String,
    pub kind: u8,
    pub shndx: u16,
    pub value: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rela {
    pub offset: u64,
    pub symbol: u32,
    pub kind: u32,
    pub addend: i64,
}

pub struct Elf<'a> {
    bytes: &'a [u8],
    pub sections: Vec<Section>,
}

fn field<const N: usize>(bytes: &[u8], at: usize) -> Result<[u8; N], String> {
    bytes
        .get(at..at.checked_add(N).ok_or("ELF offset overflow")?)
        .map(|slice| slice.try_into().expect("slice has length N"))
        .ok_or_else(|| format!("ELF truncated at {at:#x}"))
}

fn u16_at(bytes: &[u8], at: usize) -> Result<u16, String> {
    Ok(u16::from_le_bytes(field(bytes, at)?))
}

fn u32_at(bytes: &[u8], at: usize) -> Result<u32, String> {
    Ok(u32::from_le_bytes(field(bytes, at)?))
}

fn u64_at(bytes: &[u8], at: usize) -> Result<u64, String> {
    Ok(u64::from_le_bytes(field(bytes, at)?))
}

/// The NUL-terminated string at `at` in a string table.
fn cstr(table: &[u8], at: usize) -> Result<String, String> {
    let tail = table.get(at..).ok_or("string offset past its table")?;
    let end = tail.iter().position(|&b| b == 0).ok_or("unterminated string")?;
    Ok(String::from_utf8_lossy(&tail[..end]).into_owned())
}

/// Each section header with the offset of its name in the section name table.
fn section_headers(bytes: &[u8]) -> Result<Vec<(usize, Section)>, String> {
    let shoff = u64_at(bytes, E_SHOFF)? as usize;
    let shentsize = u16_at(bytes, E_SHENTSIZE)? as usize;
    let shnum = u16_at(bytes, E_SHNUM)? as usize;
    if shentsize != SECTION_HEADER_BYTES {
        return Err(format!("unexpected section header size {shentsize}"));
    }
    (0..shnum)
        .map(|index| {
            let at = shoff + index * shentsize;
            Ok((
                u32_at(bytes, at + SH_NAME)? as usize,
                Section {
                    name: String::new(),
                    kind: u32_at(bytes, at + SH_TYPE)?,
                    flags: u64_at(bytes, at + SH_FLAGS)?,
                    addr: u64_at(bytes, at + SH_ADDR)?,
                    offset: u64_at(bytes, at + SH_OFFSET)?,
                    size: u64_at(bytes, at + SH_SIZE)?,
                    link: u32_at(bytes, at + SH_LINK)?,
                    info: u32_at(bytes, at + SH_INFO)?,
                    entsize: u64_at(bytes, at + SH_ENTSIZE)?,
                },
            ))
        })
        .collect()
}

impl<'a> Elf<'a> {
    pub fn parse(bytes: &'a [u8]) -> Result<Self, String> {
        if bytes.get(..ELF_MAGIC.len()) != Some(ELF_MAGIC)
            || bytes.get(EI_CLASS) != Some(&ELF_CLASS_64)
            || bytes.get(EI_DATA) != Some(&ELF_DATA_LSB)
        {
            return Err("not a little-endian ELF64 file".into());
        }
        let raw = section_headers(bytes)?;
        let shstrndx = u16_at(bytes, E_SHSTRNDX)? as usize;
        let names = &raw.get(shstrndx).ok_or("section name table index out of range")?.1;
        let table = bytes
            .get(names.offset as usize..(names.offset + names.size) as usize)
            .ok_or("section name table out of range")?;
        let sections = raw
            .into_iter()
            .map(|(name_at, mut section)| {
                section.name = cstr(table, name_at)?;
                Ok(section)
            })
            .collect::<Result<Vec<Section>, String>>()?;
        Ok(Self { bytes, sections })
    }

    fn patches_allocated(&self, section: &Section) -> bool {
        section.kind == SHT_RELA
            && self
                .sections
                .get(section.info as usize)
                .is_some_and(|target| target.flags & SHF_ALLOC != 0)
    }

    /// The bytes of a section, or an error if its file range lies outside the file.
    fn contents(&self, section: &Section) -> Result<&'a [u8], String> {
        let start = section.offset as usize;
        let end = start.checked_add(section.size as usize).ok_or("section size overflow")?;
        self.bytes
            .get(start..end)
            .ok_or_else(|| format!("section {} lies outside the file", section.name))
    }

    /// The symbols of the first symbol table, index 0 (the null symbol) included.
    pub fn symbols(&self) -> Result<Vec<Symbol>, String> {
        let Some(table) = self.sections.iter().find(|s| s.kind == SHT_SYMTAB) else {
            return Ok(Vec::new());
        };
        let strings = self
            .sections
            .get(table.link as usize)
            .ok_or("symbol string table index out of range")?;
        let strings = self.contents(strings)?;
        let records = self.contents(table)?;
        if records.len() % SYMBOL_BYTES != 0 {
            return Err("symbol table size is not a whole number of records".into());
        }
        records
            .chunks_exact(SYMBOL_BYTES)
            .map(|record| {
                Ok(Symbol {
                    name: cstr(strings, u32_at(record, ST_NAME)? as usize)?,
                    kind: record[ST_INFO] & SYMBOL_TYPE_MASK,
                    shndx: u16_at(record, ST_SHNDX)?,
                    value: u64_at(record, ST_VALUE)?,
                })
            })
            .collect()
    }

    /// Every RELA record that applies to an allocated section. Linkers leave the relocation
    /// sections themselves unallocated, so the section each record patches decides.
    pub fn relocations(&self) -> Result<Vec<Rela>, String> {
        let mut out = Vec::new();
        for section in self.sections.iter().filter(|s| self.patches_allocated(s)) {
            if section.entsize != 0 && section.entsize != RELA_BYTES as u64 {
                return Err(format!("unexpected RELA entry size in {}", section.name));
            }
            let records = self.contents(section)?;
            if records.len() % RELA_BYTES != 0 {
                return Err(format!("{} is not a whole number of records", section.name));
            }
            for record in records.chunks_exact(RELA_BYTES) {
                let info = u64_at(record, RELA_INFO)?;
                out.push(Rela {
                    offset: u64_at(record, RELA_OFFSET)?,
                    symbol: (info >> RELA_SYMBOL_SHIFT) as u32,
                    kind: info as u32,
                    addend: u64_at(record, RELA_ADDEND)? as i64,
                });
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ELF_HEADER_BYTES: usize = 64;
    const SHF_EXECINSTR: u64 = 4;
    // Offsets of the fixture's section names in its string table.
    const SYMTAB_NAME: u32 = 19;
    const TEXT_NAME: u32 = 27;
    const RELA_TEXT_NAME: u32 = 33;
    const STRINGS: &[u8] = b"\0.strtab\0.shstrtab\0.symtab\0.text\0.rela.text\0f\0";

    /// A section header: name, type, flags, file offset, size, link and info.
    fn section_header(
        name: u32,
        kind: u32,
        flags: u64,
        offset: usize,
        size: usize,
        link: u32,
        info: u32,
    ) -> [u8; SECTION_HEADER_BYTES] {
        let mut h = [0u8; SECTION_HEADER_BYTES];
        h[SH_NAME..][..4].copy_from_slice(&name.to_le_bytes());
        h[SH_TYPE..][..4].copy_from_slice(&kind.to_le_bytes());
        h[SH_FLAGS..][..8].copy_from_slice(&flags.to_le_bytes());
        h[SH_OFFSET..][..8].copy_from_slice(&(offset as u64).to_le_bytes());
        h[SH_SIZE..][..8].copy_from_slice(&(size as u64).to_le_bytes());
        h[SH_LINK..][..4].copy_from_slice(&link.to_le_bytes());
        h[SH_INFO..][..4].copy_from_slice(&info.to_le_bytes());
        let entsize = if kind == SHT_RELA { RELA_BYTES as u64 } else { 0 };
        h[SH_ENTSIZE..][..8].copy_from_slice(&entsize.to_le_bytes());
        h
    }

    /// The symbol `f` at `value` in section 4, and one PC-relative RELA record that patches it.
    fn records() -> (Vec<u8>, Vec<u8>) {
        let mut symbol = [0u8; SYMBOL_BYTES];
        let name = (STRINGS.len() - 2) as u32;
        symbol[ST_NAME..][..4].copy_from_slice(&name.to_le_bytes());
        symbol[ST_INFO] = STT_FUNC;
        symbol[ST_SHNDX..][..2].copy_from_slice(&4u16.to_le_bytes());
        symbol[ST_VALUE..][..8].copy_from_slice(&0x401000u64.to_le_bytes());
        let mut rela = [0u8; RELA_BYTES];
        rela[..8].copy_from_slice(&0x401004u64.to_le_bytes());
        let info = (1u64 << RELA_SYMBOL_SHIFT) | u64::from(R_X86_64_PC32);
        rela[RELA_INFO..][..8].copy_from_slice(&info.to_le_bytes());
        rela[16..24].copy_from_slice(&(-8i64).to_le_bytes());
        let null = [0u8; SYMBOL_BYTES];
        (null.into_iter().chain(symbol).collect(), rela.to_vec())
    }

    /// The section headers of the fixture, in index order.
    fn headers(strings_at: usize, symbols_at: usize, relocations_at: usize) -> Vec<[u8; SECTION_HEADER_BYTES]> {
        vec![
            section_header(0, 0, 0, 0, 0, 0, 0),
            section_header(1, 3, 0, strings_at, STRINGS.len(), 0, 0),
            section_header(9, 3, 0, strings_at, 0, 0, 0),
            section_header(SYMTAB_NAME, SHT_SYMTAB, 0, symbols_at, 2 * SYMBOL_BYTES, 1, 0),
            section_header(TEXT_NAME, 1, SHF_ALLOC | SHF_EXECINSTR, 0x401000, 0x10, 0, 0),
            section_header(RELA_TEXT_NAME, SHT_RELA, 0, relocations_at, RELA_BYTES, 3, 4),
        ]
    }

    /// A file: the string table, the symbols, the RELA records, then the section headers.
    fn image() -> Vec<u8> {
        let mut file = vec![0u8; ELF_HEADER_BYTES];
        file[..ELF_MAGIC.len()].copy_from_slice(ELF_MAGIC);
        file[EI_CLASS] = ELF_CLASS_64;
        file[EI_DATA] = ELF_DATA_LSB;
        let strings_at = file.len();
        file.extend_from_slice(STRINGS);
        let symbols_at = file.len();
        let (symbols, rela) = records();
        file.extend_from_slice(&symbols);
        let relocations_at = file.len();
        file.extend_from_slice(&rela);
        let headers = headers(strings_at, symbols_at, relocations_at);
        let headers_at = file.len();
        file[E_SHOFF..][..8].copy_from_slice(&(headers_at as u64).to_le_bytes());
        file[E_SHENTSIZE..][..2].copy_from_slice(&(SECTION_HEADER_BYTES as u16).to_le_bytes());
        file[E_SHNUM..][..2].copy_from_slice(&(headers.len() as u16).to_le_bytes());
        file[E_SHSTRNDX..][..2].copy_from_slice(&1u16.to_le_bytes());
        file.extend(headers.iter().flatten());
        file
    }

    #[test]
    fn reads_sections_symbols_and_relocations() {
        let file = image();
        let elf = Elf::parse(&file).unwrap();
        let names: Vec<_> = elf.sections.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["", ".strtab", ".shstrtab", ".symtab", ".text", ".rela.text"]);
        let symbols = elf.symbols().unwrap();
        assert_eq!(symbols.len(), 2);
        assert_eq!(symbols[1].name, "f");
        assert_eq!((symbols[1].shndx, symbols[1].value), (4, 0x401000));
        let relocations = elf.relocations().unwrap();
        assert_eq!(
            relocations,
            [Rela {
                offset: 0x401004,
                symbol: 1,
                kind: R_X86_64_PC32,
                addend: -8
            }]
        );
    }

    #[test]
    fn rejects_other_files_and_truncated_tables() {
        assert!(Elf::parse(b"not an elf file at all, padded to sixty-four bytes of data....").is_err());
        let mut file = image();
        let cut = file.len() - 4;
        file.truncate(cut);
        assert!(Elf::parse(&file).and_then(|elf| elf.relocations()).is_err());
    }
}
