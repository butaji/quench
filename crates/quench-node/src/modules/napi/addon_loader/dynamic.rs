//! The dynamic section of a loaded object and the symbol tables it names: the string and symbol
//! tables, the GNU or SysV hash that finds symbols, and the definitions a lookup yields.

use super::Object;
use std::ffi::{c_char, CStr};

pub(super) const DT_NULL: i64 = 0;
pub(super) const DT_NEEDED: i64 = 1;
pub(super) const DT_PLTRELSZ: i64 = 2;
pub(super) const DT_HASH: i64 = 4;
pub(super) const DT_STRTAB: i64 = 5;
pub(super) const DT_SYMTAB: i64 = 6;
pub(super) const DT_RELA: i64 = 7;
pub(super) const DT_RELASZ: i64 = 8;
pub(super) const DT_INIT: i64 = 12;
pub(super) const DT_RPATH: i64 = 15;
pub(super) const DT_JMPREL: i64 = 23;
pub(super) const DT_INIT_ARRAY: i64 = 25;
pub(super) const DT_INIT_ARRAYSZ: i64 = 27;
pub(super) const DT_RUNPATH: i64 = 29;
pub(super) const DT_GNU_HASH: i64 = 0x6fff_fef5;
pub(super) const DT_VERSYM: i64 = 0x6fff_fff0;

const SHN_UNDEF: u16 = 0;
const STB_GLOBAL: u8 = 1;
const STB_WEAK: u8 = 2;
const STT_NOTYPE: u8 = 0;
const STT_OBJECT: u8 = 1;
const STT_FUNC: u8 = 2;
const STT_TLS: u8 = 6;
pub(super) const STT_GNU_IFUNC: u8 = 10;
/// The bit of a `DT_VERSYM` entry that marks a hidden (non-default) version.
const VERSYM_HIDDEN: u16 = 0x8000;

/// One record of the dynamic section: a tag and its value.
#[repr(C)]
#[derive(Clone, Copy)]
struct Dyn {
    tag: i64,
    value: u64,
}

/// One symbol table entry.
#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct Sym {
    name: u32,
    info: u8,
    _other: u8,
    shndx: u16,
    value: u64,
    _size: u64,
}

impl Sym {
    /// The symbol's binding (`STB_*`).
    fn bind(&self) -> u8 {
        self.info >> 4
    }

    /// The symbol's type (`STT_*`).
    pub(super) fn kind(&self) -> u8 {
        self.info & 0xf
    }

    /// Whether the symbol is defined in its object (not an import).
    pub(super) fn is_defined(&self) -> bool {
        self.shndx != SHN_UNDEF
    }

    /// Whether the symbol binds weakly, so an undefined reference to it may resolve to zero.
    pub(super) fn is_weak(&self) -> bool {
        self.bind() == STB_WEAK
    }

    /// Whether the symbol names a definition an object can export.
    fn is_definition(&self) -> bool {
        self.is_defined()
            && matches!(self.bind(), STB_GLOBAL | STB_WEAK)
            && matches!(self.kind(), STT_NOTYPE | STT_OBJECT | STT_FUNC | STT_TLS | STT_GNU_IFUNC)
    }
}

/// One RELA relocation record.
#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct Rela {
    pub(super) offset: u64,
    pub(super) info: u64,
    pub(super) addend: i64,
}

/// A table the dynamic section names by address and byte size.
#[derive(Clone, Copy, Default)]
pub(super) struct Table {
    pub(super) address: usize,
    pub(super) size: usize,
}

/// The dynamic section's contents, with addresses relocated to the object's bias.
#[derive(Default)]
pub(super) struct Dynamic {
    pub(super) needed: Vec<u64>,
    pub(super) rpath: Option<u64>,
    pub(super) runpath: Option<u64>,
    pub(super) strtab: usize,
    pub(super) symtab: usize,
    pub(super) sysv_hash: usize,
    pub(super) gnu_hash: usize,
    pub(super) versym: usize,
    pub(super) rela: Table,
    pub(super) jmprel: Table,
    pub(super) init: usize,
    pub(super) init_array: Table,
}

/// A symbol's definition: where it lives, the value TLS relocations use, the module of its
/// object's TLS block, and whether its address is an IFUNC resolver.
#[derive(Clone, Copy)]
pub(super) struct Definition {
    pub(super) address: usize,
    pub(super) value: u64,
    pub(super) module: u64,
    pub(super) ifunc: bool,
}

impl Definition {
    /// The definition of a symbol that resolved to nothing (an undefined weak reference).
    pub(super) const ABSENT: Definition = Definition {
        address: 0,
        value: 0,
        module: 0,
        ifunc: false,
    };
}

/// Reads one record of plain integers at `address`.
///
/// # Safety
/// `address` must lie in a mapped image of a loaded object and hold a `T` (any bit pattern
/// of `T` must be valid).
pub(super) unsafe fn read_record<T: Copy>(address: usize) -> T {
    // SAFETY: the caller guarantees the record is mapped; the read is unaligned-safe.
    unsafe { std::ptr::read_unaligned(address as *const T) }
}

/// A 32-bit word of a hash table at `address + 4 * index`.
fn word(address: usize, index: usize) -> u32 {
    // SAFETY: hash tables and their chains are sections of the object's mapped image, and the
    // indices come from the table headers.
    unsafe { read_record(address + 4 * index) }
}

/// The GNU hash of a symbol name.
pub(super) fn gnu_hash(name: &[u8]) -> u32 {
    name.iter()
        .fold(5381u32, |hash, &byte| hash.wrapping_mul(33).wrapping_add(byte as u32))
}

/// The SysV ELF hash of a symbol name.
pub(super) fn elf_hash(name: &[u8]) -> u32 {
    const HIGH_NIBBLE: u32 = 0xf000_0000;
    const HIGH_NIBBLE_SHIFT: u32 = 24;
    name.iter().fold(0u32, |hash, &byte| {
        let hash = hash.wrapping_shl(4).wrapping_add(byte as u32);
        let high = hash & HIGH_NIBBLE;
        let hash = if high != 0 { hash ^ (high >> HIGH_NIBBLE_SHIFT) } else { hash };
        hash & !high
    })
}

/// Parses the dynamic section at `section` (`size` bytes), relocating its addresses by `bias`.
///
/// # Safety
/// `section` must be the mapped PT_DYNAMIC segment of an object whose bias is `bias`.
pub(super) unsafe fn parse(bias: usize, section: usize, size: usize) -> Dynamic {
    let mut dynamic = Dynamic::default();
    for index in 0..size / std::mem::size_of::<Dyn>() {
        // SAFETY: the record lies inside the PT_DYNAMIC segment the caller names.
        let entry: Dyn = unsafe { read_record(section + index * std::mem::size_of::<Dyn>()) };
        if entry.tag == DT_NULL {
            break;
        }
        dynamic.record(bias, entry.tag, entry.value);
    }
    dynamic
}

impl Dynamic {
    /// Stores one dynamic entry; tags this loader does not use are ignored.
    fn record(&mut self, bias: usize, tag: i64, value: u64) {
        match tag {
            DT_NEEDED => self.needed.push(value),
            DT_RPATH => self.rpath = Some(value),
            DT_RUNPATH => self.runpath = Some(value),
            _ => self.record_table(tag, bias.wrapping_add(value as usize), value),
        }
    }

    /// Stores an entry naming a table by address, or the byte size of one.
    fn record_table(&mut self, tag: i64, address: usize, value: u64) {
        match tag {
            DT_STRTAB => self.strtab = address,
            DT_SYMTAB => self.symtab = address,
            DT_HASH => self.sysv_hash = address,
            DT_GNU_HASH => self.gnu_hash = address,
            DT_VERSYM => self.versym = address,
            DT_INIT => self.init = address,
            _ => self.record_relocation_table(tag, address, value),
        }
    }

    /// Stores the relocation and initializer tables: addresses and sizes.
    fn record_relocation_table(&mut self, tag: i64, address: usize, value: u64) {
        match tag {
            DT_RELA => self.rela.address = address,
            DT_RELASZ => self.rela.size = value as usize,
            DT_JMPREL => self.jmprel.address = address,
            DT_PLTRELSZ => self.jmprel.size = value as usize,
            DT_INIT_ARRAY => self.init_array.address = address,
            DT_INIT_ARRAYSZ => self.init_array.size = value as usize,
            _ => {}
        }
    }
}

impl Object {
    /// The symbol table entry at `index`.
    pub(super) fn sym(&self, index: usize) -> Sym {
        // SAFETY: the symbol table is part of the mapped image and `index` comes from its hash
        // chains, which name entries of that table.
        unsafe { read_record(self.dynamic.symtab + index * std::mem::size_of::<Sym>()) }
    }

    /// The name of `sym`, from the object's string table.
    pub(super) fn name_of(&self, sym: &Sym) -> &CStr {
        // SAFETY: names are NUL-terminated strings inside the mapped string table.
        unsafe { CStr::from_ptr((self.dynamic.strtab + sym.name as usize) as *const c_char) }
    }

    /// The string the string table holds at `offset`, as text.
    pub(super) fn string_at(&self, offset: u64) -> String {
        let name = self.dynamic.strtab + offset as usize;
        // SAFETY: the offset names a NUL-terminated string inside the mapped string table.
        unsafe { CStr::from_ptr(name as *const c_char) }
            .to_string_lossy()
            .into_owned()
    }

    /// The names of the libraries this object needs, in dynamic-section order.
    pub(super) fn needed_names(&self) -> Vec<String> {
        self.dynamic.needed.iter().map(|&offset| self.string_at(offset)).collect()
    }

    /// The directories of a path list (`DT_RPATH` or `DT_RUNPATH`) the object names.
    pub(super) fn path_list(&self, offset: Option<u64>) -> Vec<String> {
        offset
            .map(|offset| self.string_at(offset))
            .unwrap_or_default()
            .split(':')
            .filter(|dir| !dir.is_empty())
            .map(String::from)
            .collect()
    }

    /// The definition at symbol `index`, relocated to this object's bias.
    pub(super) fn definition_at(&self, index: usize) -> Definition {
        let sym = self.sym(index);
        Definition {
            address: self.mapping.bias.wrapping_add(sym.value as usize),
            value: sym.value,
            module: self.tls.map_or(0, |image| image.module),
            ifunc: sym.kind() == STT_GNU_IFUNC,
        }
    }

    /// The definition of `name` in this object, preferring its default version.
    pub(super) fn define(&self, name: &[u8]) -> Option<Definition> {
        let found = self.matches(name);
        let index = found
            .iter()
            .copied()
            .find(|&index| !self.is_hidden(index))
            .or_else(|| found.first().copied())?;
        Some(self.definition_at(index))
    }

    /// The symbol-table indices of this object's definitions of `name`, in chain order.
    fn matches(&self, name: &[u8]) -> Vec<usize> {
        if self.dynamic.gnu_hash != 0 {
            self.gnu_matches(name)
        } else if self.dynamic.sysv_hash != 0 {
            self.sysv_matches(name)
        } else {
            Vec::new()
        }
    }

    /// Whether symbol `index` is a definition named `name`.
    fn is_match(&self, index: usize, name: &[u8]) -> bool {
        let sym = self.sym(index);
        sym.is_definition() && self.name_of(&sym).to_bytes() == name
    }

    /// Whether symbol `index` carries a hidden version in `DT_VERSYM`.
    fn is_hidden(&self, index: usize) -> bool {
        if self.dynamic.versym == 0 {
            return false;
        }
        // SAFETY: the version table has one 16-bit entry per symbol and lies in the image.
        let version: u16 = unsafe { read_record(self.dynamic.versym + 2 * index) };
        version & VERSYM_HIDDEN != 0
    }

    /// Lookup through the GNU hash: a bloom filter, buckets, and chains.
    fn gnu_matches(&self, name: &[u8]) -> Vec<usize> {
        let table = self.dynamic.gnu_hash;
        let (buckets, symoffset) = (word(table, 0) as usize, word(table, 1) as usize);
        let (bloom_size, shift) = (word(table, 2) as usize, word(table, 3));
        let hash = gnu_hash(name);
        let bloom = table + 16;
        let bloom_word = (hash as usize / 64) % bloom_size;
        // SAFETY: the bloom filter has `bloom_size` 64-bit words after the four-word header.
        let bits: u64 = unsafe { read_record(bloom + 8 * bloom_word) };
        let mask = (1u64 << (hash % 64)) | (1u64 << ((hash >> shift) % 64));
        if bits & mask != mask {
            return Vec::new();
        }
        let bucket_base = bloom + 8 * bloom_size;
        let chain_base = bucket_base + 4 * buckets;
        let mut index = word(bucket_base, hash as usize % buckets) as usize;
        let mut found = Vec::new();
        if index < symoffset.max(1) {
            return found;
        }
        loop {
            let chain = word(chain_base, index - symoffset);
            if (chain | 1) == (hash | 1) && self.is_match(index, name) {
                found.push(index);
            }
            if chain & 1 != 0 {
                return found;
            }
            index += 1;
        }
    }

    /// Lookup through the SysV hash: buckets and chains.
    fn sysv_matches(&self, name: &[u8]) -> Vec<usize> {
        let table = self.dynamic.sysv_hash;
        let (buckets, chains_len) = (word(table, 0) as usize, word(table, 1) as usize);
        let mut found = Vec::new();
        if buckets == 0 {
            return found;
        }
        let bucket_base = table + 8;
        let chain_base = bucket_base + 4 * buckets;
        let mut index = word(bucket_base, elf_hash(name) as usize % buckets) as usize;
        for _ in 0..chains_len {
            if index == 0 || index >= chains_len {
                break;
            }
            if self.is_match(index, name) {
                found.push(index);
            }
            index = word(chain_base, index) as usize;
        }
        found
    }

    /// The number of symbols in the symbol table, from its hash table.
    pub(super) fn symbol_count(&self) -> usize {
        if self.dynamic.gnu_hash != 0 {
            return self.gnu_symbol_count();
        }
        if self.dynamic.sysv_hash != 0 {
            return word(self.dynamic.sysv_hash, 1) as usize;
        }
        0
    }

    /// The GNU table's symbol count: the highest index any bucket chain reaches, plus one.
    fn gnu_symbol_count(&self) -> usize {
        let table = self.dynamic.gnu_hash;
        let (buckets, symoffset) = (word(table, 0) as usize, word(table, 1) as usize);
        let bloom_size = word(table, 2) as usize;
        let bucket_base = table + 16 + 8 * bloom_size;
        let chain_base = bucket_base + 4 * buckets;
        let mut count = symoffset;
        for bucket in 0..buckets {
            let mut index = word(bucket_base, bucket) as usize;
            if index < symoffset {
                continue;
            }
            while word(chain_base, index - symoffset) & 1 == 0 {
                index += 1;
            }
            count = count.max(index + 1);
        }
        count
    }

    /// The defined symbol with the greatest value not above `offset`, as `dladdr` names it.
    pub(super) fn nearest_symbol(&self, offset: u64) -> Option<usize> {
        (1..self.symbol_count())
            .filter(|&index| {
                let sym = self.sym(index);
                sym.is_definition() && sym.value <= offset
            })
            .max_by_key(|&index| self.sym(index).value)
    }
}
