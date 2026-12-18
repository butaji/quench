//! Pure-Rust in-memory static ELF64 linker for `RT_OBJ` + Cranelift user `.o`.

use object::elf::{
    ELFMAG, ET_EXEC, EM_X86_64, FileHeader64, PF_R, PF_W, PF_X, PT_LOAD, R_X86_64_32,
    R_X86_64_32S, R_X86_64_64, R_X86_64_GOTPCREL, R_X86_64_GOTPCRELX, R_X86_64_NONE,
    R_X86_64_PC32, R_X86_64_PC64, R_X86_64_PLT32, R_X86_64_REX_GOTPCRELX, SHF_ALLOC, SHF_WRITE,
    SHN_ABS, SHN_COMMON, SHN_UNDEF, SHT_NOBITS, STB_GLOBAL, STB_LOCAL, STB_WEAK, SectionFlags,
    SectionType,
};
use object::read::SectionIndex;
use object::read::elf::{ElfFile64, SectionHeader, Sym, SymbolTable};
use object::LittleEndian as LE;
use rustc_hash::FxHashMap;

pub const BASE_VADDR: u64 = 0x0040_0000;
const PAGE_ALIGN: u64 = 0x1000;
const EHDR_SIZE: usize = 64;
const PHDR_SIZE: usize = 56;
const PHDR_COUNT: u16 = 2;
const HEADER_TOTAL: u64 = (EHDR_SIZE + PHDR_SIZE * PHDR_COUNT as usize) as u64;
const EI_CLASS_OFF: usize = 4;
const EI_DATA_OFF: usize = 5;
const EI_VERSION_OFF: usize = 6;
const ELFCLASS64: u8 = 2;
const ELFDATA2LSB: u8 = 1;
const EV_CURRENT: u8 = 1;
const ELF_VERSION_U32: u32 = 1;
const EHDR_TYPE_OFF: usize = 16;
const EHDR_MACHINE_OFF: usize = 18;
const EHDR_VERSION_OFF: usize = 20;
const EHDR_ENTRY_OFF: usize = 24;
const EHDR_PHOFF_OFF: usize = 32;
const EHDR_FLAGS_OFF: usize = 48;
const EHDR_EHSIZE_OFF: usize = 52;
const EHDR_PHENTSIZE_OFF: usize = 54;
const EHDR_PHNUM_OFF: usize = 56;
const PHDR_TYPE_OFF: usize = 0;
const PHDR_FLAGS_OFF: usize = 4;
const PHDR_OFFSET_OFF: usize = 8;
const PHDR_VADDR_OFF: usize = 16;
const PHDR_PADDR_OFF: usize = 24;
const PHDR_FILESZ_OFF: usize = 32;
const PHDR_MEMSZ_OFF: usize = 40;
const PHDR_ALIGN_OFF: usize = 48;
const ENTRY_SYM: &[u8] = b"_start";
const POINTER_BYTES: u64 = 8;
const WORD32_BYTES: usize = 4;
const WORD64_BYTES: usize = 8;

static RT_OBJ: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/lua_bare_rt.o"));

#[derive(Clone, Copy, PartialEq, Eq)]
enum SegKind {
    RoExec,
    RwData,
    RwBss,
}

struct PlacedSection {
    obj_idx: usize,
    sec_idx: usize,
    kind: SegKind,
    file_off: usize,
    vaddr: u64,
    size: usize,
}

struct GotTable {
    next_vaddr: u64,
    entries: Vec<(u64, u64)>,
}

struct LinkLayout {
    image: Vec<u8>,
    sections: Vec<PlacedSection>,
    sec_vaddrs: Vec<Vec<Option<u64>>>,
    globals: FxHashMap<Vec<u8>, u64>,
    got: GotTable,
    entry_vaddr: u64,
}

#[inline]
fn align_up(v: u64, align: u64) -> u64 {
    let a = align.max(1);
    let rem = v % a;
    if rem == 0 { v } else { v + (a - rem) }
}

fn should_skip_section(name: &[u8]) -> bool {
    name.starts_with(b".eh_frame")
        || name.starts_with(b".note")
        || name.starts_with(b".comment")
}

/// Returns the sorted undefined global symbol names referenced by the embedded bare runtime object.
#[cfg(test)]
pub fn rt_undefined_symbols() -> Result<Vec<String>, String> {
    let elf = ElfFile64::<LE>::parse(RT_OBJ).map_err(|e| format!("parse RT_OBJ: {e}"))?;
    let syms = elf.elf_symbol_table();
    let mut out = Vec::new();
    for sym in syms.iter() {
        let name = syms.symbol_name(LE, sym).map_err(|e| e.to_string())?;
        if !name.is_empty() && sym.st_shndx(LE) == SHN_UNDEF {
            out.push(String::from_utf8_lossy(name).into_owned());
        }
    }
    out.sort();
    Ok(out)
}

/// Links `user_obj` against the embedded bare runtime into a complete static ELF64 executable image.
pub fn link_elf64(user_obj: &[u8]) -> Result<Vec<u8>, String> {
    if RT_OBJ.is_empty() {
        return Err("bare runtime object is empty (metadata check build)".to_owned());
    }
    let objs = [
        ElfFile64::<LE>::parse(RT_OBJ).map_err(|e| format!("parse RT_OBJ: {e}"))?,
        ElfFile64::<LE>::parse(user_obj).map_err(|e| format!("parse user_obj: {e}"))?,
    ];
    let mut layout = build_layout(&objs)?;
    collect_symbols(&objs, &mut layout)?;
    apply_relocations(&objs, &mut layout)?;
    layout.entry_vaddr = *layout
        .globals
        .get(ENTRY_SYM)
        .ok_or_else(|| "missing _start symbol".to_owned())?;
    write_entry_vaddr(&mut layout.image, layout.entry_vaddr);
    Ok(layout.image)
}

fn classify_section(flags: SectionFlags, sh_type: SectionType, name: &[u8]) -> Option<SegKind> {
    if (flags.0 & SHF_ALLOC.0) == 0 || should_skip_section(name) {
        return None;
    }
    if sh_type == SHT_NOBITS {
        Some(SegKind::RwBss)
    } else if (flags.0 & SHF_WRITE.0) != 0 {
        Some(SegKind::RwData)
    } else {
        Some(SegKind::RoExec)
    }
}

fn build_layout(objs: &[ElfFile64<'_, LE>; 2]) -> Result<LinkLayout, String> {
    let mut sec_vaddrs = vec![vec![None; objs[0].elf_section_table().len()], vec![None; objs[1].elf_section_table().len()]];
    let mut placed = Vec::new();
    let mut cursor = HEADER_TOTAL;
    cursor = place_kind(objs, SegKind::RoExec, cursor, &mut placed, &mut sec_vaddrs)?;
    let ro_end = cursor;
    let rw_start_off = align_up(ro_end, PAGE_ALIGN);
    cursor = place_kind(objs, SegKind::RwData, rw_start_off, &mut placed, &mut sec_vaddrs)?;
    let got_count = count_potential_got_slots(objs);
    let got_start_off = align_up(cursor, POINTER_BYTES);
    let rw_file_end = got_start_off + (got_count as u64) * POINTER_BYTES;
    let bss_end = place_kind(objs, SegKind::RwBss, rw_file_end, &mut placed, &mut sec_vaddrs)?;
    let mut image = vec![0_u8; rw_file_end as usize];
    copy_section_bytes(objs, &placed, &mut image)?;
    let rw_filesz = rw_file_end - rw_start_off;
    let rw_memsz = bss_end - rw_start_off;
    write_elf_headers(&mut image, ro_end, rw_start_off, rw_filesz, rw_memsz);
    let got = GotTable { next_vaddr: BASE_VADDR + got_start_off, entries: Vec::with_capacity(got_count) };
    Ok(LinkLayout { image, sections: placed, sec_vaddrs, globals: FxHashMap::default(), got, entry_vaddr: 0 })
}

fn place_kind(
    objs: &[ElfFile64<'_, LE>; 2],
    want: SegKind,
    mut cursor: u64,
    placed: &mut Vec<PlacedSection>,
    sec_vaddrs: &mut [Vec<Option<u64>>],
) -> Result<u64, String> {
    for (obj_idx, elf) in objs.iter().enumerate() {
        let secs = elf.elf_section_table();
        for (sec_idx, sh) in secs.iter().enumerate() {
            let name = secs.section_name(LE, sh).map_err(|e| e.to_string())?;
            if classify_section(sh.sh_flags(LE), sh.sh_type(LE), name) != Some(want) {
                continue;
            }
            cursor = align_up(cursor, sh.sh_addralign(LE));
            let vaddr = BASE_VADDR + cursor;
            let size = sh.sh_size(LE) as usize;
            sec_vaddrs[obj_idx][sec_idx] = Some(vaddr);
            placed.push(PlacedSection { obj_idx, sec_idx, kind: want, file_off: cursor as usize, vaddr, size });
            cursor += size as u64;
        }
    }
    Ok(cursor)
}

fn copy_section_bytes(
    objs: &[ElfFile64<'_, LE>; 2],
    placed: &[PlacedSection],
    image: &mut [u8],
) -> Result<(), String> {
    for sec in placed {
        if sec.kind == SegKind::RwBss || sec.size == 0 {
            continue;
        }
        let raw_bytes = objs[sec.obj_idx]
            .elf_section_table()
            .section(SectionIndex(sec.sec_idx))
            .map_err(|e| e.to_string())?
            .data(LE, objs[sec.obj_idx].data())
            .map_err(|e| e.to_string())?;
        let take = sec.size.min(raw_bytes.len());
        image[sec.file_off..sec.file_off + take].copy_from_slice(&raw_bytes[..take]);
    }
    Ok(())
}

fn count_potential_got_slots(objs: &[ElfFile64<'_, LE>; 2]) -> usize {
    let mut count = 0;
    for elf in objs {
        let secs = elf.elf_section_table();
        for sh in secs.iter() {
            if let Ok(Some((relas, _))) = sh.rela(LE, elf.data()) {
                count += relas
                    .iter()
                    .filter(|r| matches!(r.r_type(LE, false), R_X86_64_GOTPCREL | R_X86_64_GOTPCRELX | R_X86_64_REX_GOTPCRELX))
                    .count();
            }
        }
    }
    count
}

fn collect_symbols(objs: &[ElfFile64<'_, LE>; 2], layout: &mut LinkLayout) -> Result<(), String> {
    for (obj_idx, elf) in objs.iter().enumerate() {
        let syms = elf.elf_symbol_table();
        for sym in syms.iter() {
            let bind = sym.st_bind();
            if bind != STB_GLOBAL && bind != STB_WEAK {
                continue;
            }
            let shndx = sym.st_shndx(LE);
            if shndx == SHN_UNDEF || shndx == SHN_COMMON {
                continue;
            }
            let Some(vaddr) = symbol_vaddr_in(obj_idx, sym, &layout.sec_vaddrs)? else {
                continue;
            };
            let name = syms.symbol_name(LE, sym).map_err(|e| e.to_string())?;
            if name.is_empty() {
                continue;
            }
            if bind == STB_GLOBAL || !layout.globals.contains_key(name) {
                layout.globals.insert(name.to_vec(), vaddr);
            }
        }
    }
    Ok(())
}

fn symbol_vaddr_in(
    obj_idx: usize,
    sym: &object::elf::Sym64<LE>,
    sec_vaddrs: &[Vec<Option<u64>>],
) -> Result<Option<u64>, String> {
    let shndx = sym.st_shndx(LE);
    if shndx == SHN_ABS {
        return Ok(Some(sym.st_value(LE)));
    }
    let Some(base) = sec_vaddrs[obj_idx].get(shndx.0 as usize).copied().flatten() else {
        return Ok(None);
    };
    Ok(Some(base + sym.st_value(LE)))
}

fn resolve_sym(
    obj_idx: usize,
    syms: &SymbolTable<'_, FileHeader64<LE>>,
    sym_idx: u32,
    layout: &LinkLayout,
) -> Result<u64, String> {
    let sym = syms.symbols().get(sym_idx as usize).ok_or_else(|| "bad symbol index".to_owned())?;
    let name = syms.symbol_name(LE, sym).map_err(|e| e.to_string())?;
    if sym.st_shndx(LE) == SHN_UNDEF {
        return layout
            .globals
            .get(name)
            .copied()
            .ok_or_else(|| format!("unresolved symbol: {}", String::from_utf8_lossy(name)));
    }
    if sym.st_bind() != STB_LOCAL && !name.is_empty()
        && let Some(&v) = layout.globals.get(name)
    {
        return Ok(v);
    }
    symbol_vaddr_in(obj_idx, sym, &layout.sec_vaddrs)?
        .ok_or_else(|| format!("symbol in skipped section: {}", String::from_utf8_lossy(name)))
}

fn apply_relocations(objs: &[ElfFile64<'_, LE>; 2], layout: &mut LinkLayout) -> Result<(), String> {
    let sec_list: Vec<_> = layout.sections.iter().map(|s| (s.obj_idx, s.sec_idx, s.file_off, s.vaddr, s.kind)).collect();
    for (obj_idx, sec_idx, file_off, sec_vaddr, kind) in sec_list {
        if kind == SegKind::RwBss {
            continue;
        }
        let elf = &objs[obj_idx];
        let secs = elf.elf_section_table();
        let links = elf.elf_relocation_sections();
        let syms = elf.elf_symbol_table();
        let tables = std::iter::successors(links.get(SectionIndex(sec_idx)), |&at| links.get(at));
        for rela_sec_idx in tables {
            let rela_sh = secs.section(rela_sec_idx).map_err(|e| e.to_string())?;
            let Some((relas, _)) = rela_sh.rela(LE, elf.data()).map_err(|e| e.to_string())? else {
                continue;
            };
            for rela in relas {
                let target_sym = resolve_sym(obj_idx, &syms, rela.r_sym(LE, false), layout)?;
                patch_rela(layout, file_off, sec_vaddr, rela, target_sym)?;
            }
        }
    }
    Ok(())
}

fn patch_rela(
    layout: &mut LinkLayout,
    file_off: usize,
    sec_vaddr: u64,
    rela: &object::elf::Rela64<LE>,
    sym_vaddr: u64,
) -> Result<(), String> {
    let off = rela.r_offset.get(LE) as usize;
    let p_vaddr = sec_vaddr + off as u64;
    let p_file = file_off + off;
    let addend = rela.r_addend.get(LE);
    let rtype = rela.r_type(LE, false);
    match rtype {
        R_X86_64_NONE => {}
        R_X86_64_64 => write_u64_le(&mut layout.image, p_file, (sym_vaddr as i64).wrapping_add(addend) as u64),
        R_X86_64_PC64 => write_u64_le(&mut layout.image, p_file, (sym_vaddr as i64).wrapping_add(addend).wrapping_sub(p_vaddr as i64) as u64),
        R_X86_64_PC32 | R_X86_64_PLT32 => write_disp32(&mut layout.image, p_file, (sym_vaddr as i64).wrapping_add(addend) - (p_vaddr as i64))?,
        R_X86_64_32 => write_u32_le(&mut layout.image, p_file, u32::try_from((sym_vaddr as i64).wrapping_add(addend)).map_err(|_| "R_X86_64_32 overflow")?),
        R_X86_64_32S => write_disp32(&mut layout.image, p_file, (sym_vaddr as i64).wrapping_add(addend))?,
        R_X86_64_GOTPCREL | R_X86_64_GOTPCRELX | R_X86_64_REX_GOTPCRELX => {
            let got_slot = alloc_got_slot(layout, sym_vaddr);
            write_disp32(&mut layout.image, p_file, (got_slot as i64).wrapping_add(addend) - (p_vaddr as i64))?;
        }
        _ => return Err(format!("unsupported ELF relocation type {rtype}")),
    }
    Ok(())
}

fn alloc_got_slot(layout: &mut LinkLayout, sym_vaddr: u64) -> u64 {
    if let Some((_, slot)) = layout.got.entries.iter().find(|(s, _)| *s == sym_vaddr) {
        return *slot;
    }
    let slot = layout.got.next_vaddr;
    layout.got.next_vaddr += POINTER_BYTES;
    layout.got.entries.push((sym_vaddr, slot));
    let file_off = (slot - BASE_VADDR) as usize;
    write_u64_le(&mut layout.image, file_off, sym_vaddr);
    slot
}

#[inline]
fn write_disp32(buf: &mut [u8], off: usize, val: i64) -> Result<(), String> {
    let i = i32::try_from(val).map_err(|_| format!("reloc disp32 overflow: {val}"))?;
    buf[off..off + WORD32_BYTES].copy_from_slice(&i.to_le_bytes());
    Ok(())
}

#[inline]
fn write_u32_le(buf: &mut [u8], off: usize, val: u32) {
    buf[off..off + WORD32_BYTES].copy_from_slice(&val.to_le_bytes());
}

#[inline]
fn write_u64_le(buf: &mut [u8], off: usize, val: u64) {
    buf[off..off + WORD64_BYTES].copy_from_slice(&val.to_le_bytes());
}

#[inline]
fn write_u16_le(buf: &mut [u8], off: usize, val: u16) {
    buf[off..off + std::mem::size_of::<u16>()].copy_from_slice(&val.to_le_bytes());
}

fn write_elf_headers(
    image: &mut [u8],
    ro_size: u64,
    rw_off: u64,
    rw_filesz: u64,
    rw_memsz: u64,
) {
    image[..ELFMAG.len()].copy_from_slice(&ELFMAG);
    image[EI_CLASS_OFF] = ELFCLASS64;
    image[EI_DATA_OFF] = ELFDATA2LSB;
    image[EI_VERSION_OFF] = EV_CURRENT;
    write_u16_le(image, EHDR_TYPE_OFF, ET_EXEC.0);
    write_u16_le(image, EHDR_MACHINE_OFF, EM_X86_64.0);
    write_u32_le(image, EHDR_VERSION_OFF, ELF_VERSION_U32);
    write_u64_le(image, EHDR_PHOFF_OFF, EHDR_SIZE as u64);
    write_u32_le(image, EHDR_FLAGS_OFF, 0);
    write_u16_le(image, EHDR_EHSIZE_OFF, EHDR_SIZE as u16);
    write_u16_le(image, EHDR_PHENTSIZE_OFF, PHDR_SIZE as u16);
    write_u16_le(image, EHDR_PHNUM_OFF, PHDR_COUNT);
    write_phdr(image, EHDR_SIZE, PF_R.0 | PF_X.0, 0, BASE_VADDR, ro_size, ro_size);
    write_phdr(image, EHDR_SIZE + PHDR_SIZE, PF_R.0 | PF_W.0, rw_off, BASE_VADDR + rw_off, rw_filesz, rw_memsz);
}

fn write_phdr(buf: &mut [u8], base: usize, flags: u32, off: u64, vaddr: u64, filesz: u64, memsz: u64) {
    write_u32_le(buf, base + PHDR_TYPE_OFF, PT_LOAD.0);
    write_u32_le(buf, base + PHDR_FLAGS_OFF, flags);
    write_u64_le(buf, base + PHDR_OFFSET_OFF, off);
    write_u64_le(buf, base + PHDR_VADDR_OFF, vaddr);
    write_u64_le(buf, base + PHDR_PADDR_OFF, vaddr);
    write_u64_le(buf, base + PHDR_FILESZ_OFF, filesz);
    write_u64_le(buf, base + PHDR_MEMSZ_OFF, memsz);
    write_u64_le(buf, base + PHDR_ALIGN_OFF, PAGE_ALIGN);
}

fn write_entry_vaddr(image: &mut [u8], entry: u64) {
    write_u64_le(image, EHDR_ENTRY_OFF, entry);
}
