//! The ELF64 that `qx build` writes: the bootstrap executable with the image's segments added.
//! The bootstrap's own bytes stay where they are; a new program header table (the old entries and
//! the image's `PT_LOAD`s) and the segments' bytes are appended, page-aligned, and the ELF header
//! points at the new table. The new table is itself mapped, so the kernel's `AT_PHDR` names it.

use super::layout::PAGE;

const ELF_MAGIC: &[u8; 4] = b"\x7fELF";
const CLASS_64: u8 = 2;
const LITTLE_ENDIAN: u8 = 1;
const ET_EXEC: u16 = 2;
/// Offsets in the ELF header.
const EI_CLASS: usize = 4;
const EI_DATA: usize = 5;
const E_TYPE: usize = 16;
const E_PHOFF: usize = 32;
const E_PHENTSIZE: usize = 54;
const E_PHNUM: usize = 56;
const E_SHOFF: usize = 40;
const E_SHENTSIZE: usize = 58;
const E_SHNUM: usize = 60;
const E_SHSTRNDX: usize = 62;
/// Offsets in a section header.
const SH_NAME: usize = 0;
const SH_OFFSET: usize = 24;
const SH_SIZE: usize = 32;
/// The size of one program header, and the table's alignment.
pub const PHDR_SIZE: usize = 56;
const PHDR_ALIGN: u64 = 8;

pub const PT_LOAD: u32 = 1;
/// The program header table's own entry: loaders that do not ask the kernel (valgrind) find the
/// table by it.
pub const PT_PHDR: u32 = 6;
pub const PF_X: u32 = 1;
pub const PF_W: u32 = 2;
pub const PF_R: u32 = 4;

/// A program header (`Elf64_Phdr`; `p_paddr` is written equal to `p_vaddr`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Phdr {
    pub kind: u32,
    pub flags: u32,
    pub offset: u64,
    pub vaddr: u64,
    pub filesz: u64,
    pub memsz: u64,
    pub align: u64,
}

/// A segment to add: `bytes` at `vaddr`, zero-filled up to `memsz`.
pub struct Segment<'a> {
    pub vaddr: usize,
    pub flags: u32,
    pub bytes: &'a [u8],
    pub memsz: usize,
}

fn u16_at(b: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([b[at], b[at + 1]])
}

fn u64_at(b: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(b[at..at + 8].try_into().expect("8 bytes"))
}

impl Phdr {
    /// The header in its bytes `b`.
    pub fn read(b: &[u8; PHDR_SIZE]) -> Phdr {
        let u32_at = |at: usize| u32::from_le_bytes(b[at..at + 4].try_into().expect("4 bytes"));
        let [offset, vaddr, _, filesz, memsz, align] = std::array::from_fn(|i| u64_at(b, 8 + 8 * i));
        Phdr { kind: u32_at(0), flags: u32_at(4), offset, vaddr, filesz, memsz, align }
    }

    fn write(&self, out: &mut Vec<u8>) {
        out.extend(self.kind.to_le_bytes());
        out.extend(self.flags.to_le_bytes());
        for w in [self.offset, self.vaddr, self.vaddr, self.filesz, self.memsz, self.align] {
            out.extend(w.to_le_bytes());
        }
    }

    fn load(flags: u32, offset: usize, vaddr: usize, filesz: usize, memsz: usize) -> Phdr {
        let w = |n: usize| n as u64;
        Phdr { kind: PT_LOAD, flags, offset: w(offset), vaddr: w(vaddr), filesz: w(filesz), memsz: w(memsz), align: w(PAGE) }
    }

    fn end(&self) -> u64 {
        self.vaddr + self.memsz
    }
}

/// The program headers of a little-endian ELF64 executable.
pub fn phdrs(elf: &[u8]) -> Result<Vec<Phdr>, String> {
    let ok = elf.len() > E_PHNUM + 2 && elf.starts_with(ELF_MAGIC) && elf[EI_CLASS] == CLASS_64 && elf[EI_DATA] == LITTLE_ENDIAN;
    if !ok || u16_at(elf, E_TYPE) != ET_EXEC || usize::from(u16_at(elf, E_PHENTSIZE)) != PHDR_SIZE {
        return Err("not a non-PIE little-endian ELF64 executable (ET_EXEC): the bootstrap must load at its link address".into());
    }
    let (off, n) = (u64_at(elf, E_PHOFF) as usize, usize::from(u16_at(elf, E_PHNUM)));
    let table = elf.get(off..off + n * PHDR_SIZE).ok_or("program header table out of the file")?;
    Ok(table.as_chunks::<PHDR_SIZE>().0.iter().map(Phdr::read).collect())
}

fn pad_to_page(out: &mut Vec<u8>) {
    out.resize(out.len().next_multiple_of(PAGE), 0);
}

/// The loads that would collide: an added segment overlapping one already there.
fn check_free(old: &[Phdr], added: &[Phdr]) -> Result<(), String> {
    let loads = old.iter().filter(|p| p.kind == PT_LOAD);
    match loads.flat_map(|o| added.iter().map(move |a| (o, a))).find(|(o, a)| a.vaddr < o.end() && o.vaddr < a.end()) {
        Some((o, a)) => Err(format!("segment at {:#x} overlaps the bootstrap's at {:#x} (already an image?)", a.vaddr, o.vaddr)),
        None => Ok(()),
    }
}

/// `bootstrap` with `segs` added (in ascending address order, above the bootstrap's own).
/// The table is mapped at its file offset past the first load's base, so that `first vaddr + e_phoff`
/// names it: the kernel's `AT_PHDR` is the mapping that holds `e_phoff`, but qemu-user's is that sum,
/// and musl's TLS setup reads the table through it.
pub fn with_segments(bootstrap: &[u8], segs: &[Segment]) -> Result<Vec<u8>, String> {
    let old: Vec<Phdr> = phdrs(bootstrap)?.into_iter().filter(|p| p.kind != PT_PHDR).collect();
    let first = old.iter().find(|p| p.kind == PT_LOAD).ok_or("bootstrap: no PT_LOAD")?;
    let base = (first.vaddr - first.offset) as usize;
    let mut out = bootstrap.to_vec();
    pad_to_page(&mut out);
    let table_at = out.len();
    let table_len = (old.len() + 2 + segs.len()) * PHDR_SIZE;
    let mut at = (table_at + table_len).next_multiple_of(PAGE);
    let table = Phdr::load(PF_R, table_at, base + table_at, table_len, table_len);
    let mut added = vec![table];
    for s in segs {
        added.push(Phdr::load(s.flags, at, s.vaddr, s.bytes.len(), s.memsz));
        at = (at + s.bytes.len()).next_multiple_of(PAGE);
    }
    check_free(&old, &added)?;
    let last_load = old.iter().rposition(|p| p.kind == PT_LOAD).map_or(0, |i| i + 1);
    let self_entry = Phdr { kind: PT_PHDR, align: PHDR_ALIGN, ..table };
    let entries = std::iter::once(&self_entry).chain(&old[..last_load]).chain(&added).chain(&old[last_load..]);
    entries.for_each(|p| p.write(&mut out));
    for s in segs {
        pad_to_page(&mut out);
        out.extend_from_slice(s.bytes);
    }
    out[E_PHOFF..E_PHOFF + 8].copy_from_slice(&(table_at as u64).to_le_bytes());
    let n = u16::try_from(table_len / PHDR_SIZE).map_err(|_| "too many program headers")?;
    out[E_PHNUM..E_PHNUM + 2].copy_from_slice(&n.to_le_bytes());
    Ok(out)
}

fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(b[at..at + 4].try_into().expect("4 bytes"))
}

/// The file bytes of the section named `name`.
pub fn section<'e>(elf: &'e [u8], name: &str) -> Option<&'e [u8]> {
    let (off, size, n) = (u64_at(elf, E_SHOFF) as usize, usize::from(u16_at(elf, E_SHENTSIZE)), usize::from(u16_at(elf, E_SHNUM)));
    let header = |i: usize| elf.get(off + i * size..off + (i + 1) * size);
    let bytes = |h: &[u8]| elf.get(u64_at(h, SH_OFFSET) as usize..(u64_at(h, SH_OFFSET) + u64_at(h, SH_SIZE)) as usize);
    let names = bytes(header(usize::from(u16_at(elf, E_SHSTRNDX)))?)?;
    let named = |h: &&[u8]| names.get(u32_at(h, SH_NAME) as usize..).is_some_and(|s| s.split(|&c| c == 0).next() == Some(name.as_bytes()));
    (0..n).filter_map(header).find(named).and_then(bytes)
}
