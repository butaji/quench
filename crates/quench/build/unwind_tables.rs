//! Drops the unwind tables of the strict images' support object. It is built `panic=abort`, yet
//! the functions that inline the prebuilt `core` keep its personality, and LLVM writes a frame
//! description for every function with one (`.eh_frame`, 1 KB of a richards image, x86_64,
//! 2026-12-05). Nothing reads them: nothing unwinds, and a throw walks the frame records
//! (`aot::residual::unwind`). The sections become `SHT_NULL`, which linkers skip, so the image
//! links none of them.

use std::{fs, path::Path};

/// The unwind table and its relocations.
const UNWIND_SECTIONS: [&[u8]; 2] = [b".eh_frame", b".rela.eh_frame"];
/// The ELF64 file header: the identification a little-endian ELF64 object starts with, and the
/// offsets of the section table's offset, entry size, entry count and name table index.
const ELF64_LE: [u8; 6] = [0x7f, b'E', b'L', b'F', 2, 1];
const SHOFF: usize = 0x28;
const SHENTSIZE: usize = 0x3A;
const SHNUM: usize = 0x3C;
const SHSTRNDX: usize = 0x3E;
/// A section header's offsets of its name, its type and its file offset; the type linkers skip.
const SH_NAME: usize = 0x00;
const SH_TYPE: usize = 0x04;
const SH_OFFSET: usize = 0x18;
const SHT_NULL: u32 = 0;
/// The widths of the ELF64 half-word, word and extended-word fields, and the bits in a byte.
const HALF: usize = 2;
const WORD: usize = 4;
const XWORD: usize = 8;
const BYTE_BITS: u32 = 8;

/// Drops the unwind sections of the object at `path`; an object that is not little-endian ELF64
/// is left as it is.
pub fn drop_unwind_tables(path: &Path) {
    let mut object = fs::read(path).expect("read the support object");
    if !object.starts_with(&ELF64_LE) {
        return;
    }
    let field = |object: &[u8], at: usize, width: usize| {
        object[at..at + width]
            .iter()
            .rev()
            .fold(0, |value, byte| value << BYTE_BITS | usize::from(*byte))
    };
    let (table, entry) = (
        field(&object, SHOFF, XWORD),
        field(&object, SHENTSIZE, HALF),
    );
    let header = |index: usize| table + index * entry;
    let names = field(
        &object,
        header(field(&object, SHSTRNDX, HALF)) + SH_OFFSET,
        XWORD,
    );
    for index in 0..field(&object, SHNUM, HALF) {
        let name = &object[names + field(&object, header(index) + SH_NAME, WORD)..];
        let name = &name[..name
            .iter()
            .position(|byte| *byte == 0)
            .unwrap_or(name.len())];
        if UNWIND_SECTIONS.contains(&name) {
            let at = header(index) + SH_TYPE;
            object[at..at + WORD].copy_from_slice(&SHT_NULL.to_le_bytes());
        }
    }
    fs::write(path, object).expect("write the support object");
}
