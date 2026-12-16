//! u-jit installer: places the functions of a [`MemorySink`] in executable memory and patches
//! their relocations, so a lowered block can be called.
//!
//! The mapping has two parts. The code pages come first: every function starts on a
//! [`FUNCTION_ALIGN`] boundary and the part is made `PROT_READ | PROT_EXEC` once patched. The data
//! pages follow: static data objects (zeroed, [`WORD`]-aligned) and one [`WORD`] cell slot per
//! cell, all `PROT_READ | PROT_WRITE` so a mutation edge can rewrite a slot.
//!
//! Cranelift's [`CodeReloc`] is a foreign enum with a kind for every ISA. The memory sink only
//! produces the x86-64 and AArch64 kinds named in [`patch`] on the ISAs this crate lowers for;
//! any other kind is [`InstallError::UnsupportedReloc`].

use std::io;
use std::ptr;
use std::slice;

use cranelift_codegen::binemit::Reloc as CodeReloc;

use super::{Compiled, MemorySink, Reloc, Target};

/// Alignment of every function's entry, in bytes.
const FUNCTION_ALIGN: usize = 16;
/// Alignment and width of a data object's pointer-sized unit, and of a cell slot, in bytes.
const WORD: usize = 8;
/// Width of an absolute 4-byte relocation field, in bytes.
const ABS4_WIDTH: usize = 4;
/// Width of an x86 PC-relative relocation field, in bytes.
const PCREL4_WIDTH: usize = 4;
/// Width of an AArch64 instruction, in bytes.
const INSN_WIDTH: usize = 4;
/// Bits of an AArch64 `BL` instruction that hold its word offset.
const ARM64_CALL_BITS: u32 = 26;
/// Mask of the AArch64 `BL` word offset within the instruction.
const ARM64_CALL_MASK: u32 = (1 << ARM64_CALL_BITS) - 1;

/// Why the functions of a [`MemorySink`] could not be installed.
#[derive(Debug)]
pub enum InstallError {
    /// The anonymous mapping could not be created.
    Map(io::Error),
    /// The code pages could not be made executable.
    Protect(io::Error),
    /// The system reports no page size.
    PageSize,
    /// A relocation calls block `N`, which the sink did not compile.
    MissingBlock(u32),
    /// A relocation names runtime edge `N`, which the caller's edge table does not supply.
    MissingEdge(u32),
    /// A relocation names code cell `N`, which the caller's cell table does not supply.
    MissingCell(u32),
    /// A relocation names static data object `N`, which the sink did not declare.
    MissingData(u32),
    /// A relocation's patch field lies outside the bytes of its function.
    BadSite,
    /// A patched value does not fit the field of its relocation.
    OutOfRange,
    /// The relocation kind is not one the memory sink produces on the supported ISAs.
    UnsupportedReloc(CodeReloc),
}

/// Where one compiled function lands in the mapping.
#[derive(Clone, Copy, Debug)]
struct Placed {
    /// Block whose function this is.
    id: u32,
    /// Offset of the function's first byte from the start of the mapping.
    offset: usize,
    /// Length of the function's code in bytes.
    len: usize,
}

/// Offsets of every part of the mapping.
#[derive(Debug)]
struct Layout {
    /// Compiled functions, in the sink's order.
    functions: Vec<Placed>,
    /// Offset of each static data object, indexed by data id.
    data: Vec<usize>,
    /// Offset of cell slot 0.
    cells: usize,
    /// Number of cell slots.
    cell_count: usize,
    /// Length of the code pages: a whole number of pages from the start of the mapping.
    code_len: usize,
    /// Length of the whole mapping: a whole number of pages.
    total_len: usize,
}

/// Executable copy of a [`MemorySink`]'s functions, with their data and cell slots.
///
/// Owns the mapping: dropping it unmaps the code, so every pointer it hands out is valid only
/// while it lives.
pub struct Installed {
    /// Start of the mapping.
    base: *mut u8,
    /// Where everything lives inside the mapping.
    layout: Layout,
}

impl Drop for Installed {
    fn drop(&mut self) {
        // SAFETY: `base` and `total_len` are the mapping `Installed::map` created, and nothing
        // else unmaps it; the pointers handed out borrow `self`, so none outlives this call.
        unsafe { libc::munmap(self.base.cast(), self.layout.total_len) };
    }
}

impl Installed {
    /// Address of the entry of block `block`'s function, or `None` when the sink did not compile it.
    pub fn entry(&self, block: u32) -> Option<*const u8> {
        let placed = self.layout.functions.iter().find(|f| f.id == block)?;
        Some(self.base.wrapping_add(placed.offset).cast_const())
    }

    /// Address of the slot of code cell `index`, which holds the cell's current code address;
    /// `None` when `index` is not one of the installed cells.
    pub fn cell_slot(&self, index: u32) -> Option<*mut *const u8> {
        let index = index as usize;
        (index < self.layout.cell_count).then(|| {
            self.base
                .wrapping_add(self.layout.cells + index * WORD)
                .cast()
        })
    }

    /// Map the whole layout read-write, zeroed.
    fn map(layout: Layout) -> Result<Self, InstallError> {
        // SAFETY: a null hint with an anonymous private mapping aliases nothing the process holds.
        let base = unsafe {
            libc::mmap(
                ptr::null_mut(),
                layout.total_len,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_PRIVATE | libc::MAP_ANONYMOUS,
                -1,
                0,
            )
        };
        if base == libc::MAP_FAILED {
            return Err(InstallError::Map(io::Error::last_os_error()));
        }
        Ok(Self {
            base: base.cast(),
            layout,
        })
    }

    /// Make the code pages read-and-execute; the data pages stay writable.
    fn protect_code(&self) -> Result<(), InstallError> {
        // SAFETY: the code pages are the first `code_len` bytes of the mapping `self` owns, and
        // no Rust reference into them remains once `populate` has returned.
        let status = unsafe {
            libc::mprotect(
                self.base.cast(),
                self.layout.code_len,
                libc::PROT_READ | libc::PROT_EXEC,
            )
        };
        if status != 0 {
            return Err(InstallError::Protect(io::Error::last_os_error()));
        }
        Ok(())
    }
}

/// Place the functions of `sink` in executable memory, with its data objects and one cell slot
/// per entry of `cells` (each holding that cell's current code address), and patch every
/// relocation: `edges[n]` is the address of runtime edge `n`.
pub fn install(
    sink: &MemorySink,
    edges: &[*const u8],
    cells: &[*const u8],
) -> Result<Installed, InstallError> {
    let page = page_size()?;
    let installed = Installed::map(Layout::new(sink, cells.len(), page))?;
    populate(&installed, sink, edges, cells)?;
    installed.protect_code()?;
    clear_icache(installed.base, installed.layout.code_len);
    Ok(installed)
}

/// The system page size, which separates the code pages from the data pages.
fn page_size() -> Result<usize, InstallError> {
    // SAFETY: `sysconf` with a valid name has no preconditions.
    let raw = unsafe { libc::sysconf(libc::_SC_PAGESIZE) };
    usize::try_from(raw)
        .ok()
        .filter(|&size| size > 0)
        .ok_or(InstallError::PageSize)
}

/// Round `value` up to a multiple of `align`, which is a power of two or any positive size.
fn align_up(value: usize, align: usize) -> usize {
    value.div_ceil(align) * align
}

/// Offsets of consecutive objects of `sizes` starting at `start`, each aligned to `align`, and
/// the offset just past the last one.
fn place(start: usize, sizes: impl Iterator<Item = usize>, align: usize) -> (Vec<usize>, usize) {
    let mut cursor = start;
    let offsets = sizes
        .map(|size| {
            let at = align_up(cursor, align);
            cursor = at + size;
            at
        })
        .collect();
    (offsets, cursor)
}

impl Layout {
    /// Lay out `sink`'s functions, its data objects and `cell_count` cell slots in pages of `page` bytes.
    fn new(sink: &MemorySink, cell_count: usize, page: usize) -> Self {
        let code_sizes = sink.compiled().iter().map(|c| c.bytes.len());
        let (code_offsets, code_end) = place(0, code_sizes, FUNCTION_ALIGN);
        let code_len = align_up(code_end, page);
        let data_sizes = sink.data_sizes().iter().map(|&size| size as usize);
        let (data, data_end) = place(code_len, data_sizes, WORD);
        let cells = align_up(data_end, WORD);
        let cells_end = cells + cell_count * WORD;
        let functions = sink
            .compiled()
            .iter()
            .zip(code_offsets)
            .map(|(c, offset)| placed(c, offset))
            .collect();
        Self {
            functions,
            data,
            cells,
            cell_count,
            code_len,
            total_len: align_up(cells_end, page).max(page),
        }
    }

    /// Address of the target `target` in a mapping that starts at `base`.
    fn resolve(
        &self,
        base: usize,
        target: Target,
        edges: &[*const u8],
    ) -> Result<usize, InstallError> {
        match target {
            Target::Block(n) => self
                .functions
                .iter()
                .find(|f| f.id == n)
                .map(|f| base + f.offset)
                .ok_or(InstallError::MissingBlock(n)),
            Target::Edge(n) => edges
                .get(n as usize)
                .map(|&edge| edge as usize)
                .ok_or(InstallError::MissingEdge(n)),
            Target::Cell(n) if (n as usize) < self.cell_count => {
                Ok(base + self.cells + n as usize * WORD)
            }
            Target::Cell(n) => Err(InstallError::MissingCell(n)),
            Target::Data(n) => self
                .data
                .get(n as usize)
                .map(|&offset| base + offset)
                .ok_or(InstallError::MissingData(n)),
        }
    }
}

/// The placement of compiled function `c` at `offset`.
fn placed(c: &Compiled, offset: usize) -> Placed {
    Placed {
        id: c.id,
        offset,
        len: c.bytes.len(),
    }
}

/// Copy the code and the cell addresses into the mapping, then patch every relocation.
fn populate(
    installed: &Installed,
    sink: &MemorySink,
    edges: &[*const u8],
    cells: &[*const u8],
) -> Result<(), InstallError> {
    let layout = &installed.layout;
    let base = installed.base as usize;
    // SAFETY: `installed` maps `total_len` writable bytes at `base`, owned by it and not yet
    // executable; this slice is the only reference into the mapping until it is dropped.
    let region = unsafe { slice::from_raw_parts_mut(installed.base, layout.total_len) };
    for (placed, code) in layout.functions.iter().zip(sink.compiled()) {
        let at = placed.offset;
        region_at(region, at, placed.len)?.copy_from_slice(&code.bytes);
    }
    for (index, &address) in cells.iter().enumerate() {
        let at = layout.cells + index * WORD;
        region_at(region, at, WORD)?.copy_from_slice(&(address as u64).to_le_bytes());
    }
    for (placed, code) in layout.functions.iter().zip(sink.compiled()) {
        for reloc in &code.relocs {
            let target = layout.resolve(base, reloc.target, edges)?;
            patch(region, base, placed, reloc, target)?;
        }
    }
    Ok(())
}

/// `len` bytes of `region` at `at`, or [`InstallError::BadSite`] when they are not in it.
fn region_at(region: &mut [u8], at: usize, len: usize) -> Result<&mut [u8], InstallError> {
    region.get_mut(at..at + len).ok_or(InstallError::BadSite)
}

/// The `N`-byte patch field of `reloc` inside `placed`, which must lie within that function.
fn field<'a, const N: usize>(
    region: &'a mut [u8],
    placed: &Placed,
    reloc: &Reloc,
) -> Result<&'a mut [u8; N], InstallError> {
    let offset = reloc.offset as usize;
    if offset + N > placed.len {
        return Err(InstallError::BadSite);
    }
    region_at(region, placed.offset + offset, N)?
        .try_into()
        .map_err(|_| InstallError::BadSite)
}

/// `target` plus the relocation's addend, as a signed value.
fn absolute(target: usize, addend: i64) -> Result<i64, InstallError> {
    i64::try_from(target)
        .ok()
        .and_then(|target| target.checked_add(addend))
        .ok_or(InstallError::OutOfRange)
}

/// Displacement from the patch site at `site` to `target` plus the addend.
fn displacement(target: usize, addend: i64, site: usize) -> Result<i64, InstallError> {
    let site = i64::try_from(site).map_err(|_| InstallError::OutOfRange)?;
    absolute(target, addend)?
        .checked_sub(site)
        .ok_or(InstallError::OutOfRange)
}

/// Word offset of an AArch64 `BL` from the site at `site` to `target` plus the addend: the
/// displacement in instructions, which must be whole and fit the instruction's signed field.
fn arm64_word(target: usize, addend: i64, site: usize) -> Result<i64, InstallError> {
    let bytes = displacement(target, addend, site)?;
    let word_width = i64::try_from(INSN_WIDTH).map_err(|_| InstallError::OutOfRange)?;
    if bytes % word_width != 0 {
        return Err(InstallError::OutOfRange);
    }
    let limit = 1_i64 << (ARM64_CALL_BITS - 1);
    let word = bytes / word_width;
    if (-limit..limit).contains(&word) {
        Ok(word)
    } else {
        Err(InstallError::OutOfRange)
    }
}

/// Patch one relocation of `placed` whose target address is `target`; `base` is the mapping's
/// start, so the patch site's address is `base + placed.offset + reloc.offset`.
///
/// Kinds: [`CodeReloc::Abs8`] writes the 8-byte address; [`CodeReloc::Abs4`] the 4-byte address;
/// the three x86-64 PC-relative kinds (plain, call, and PLT call) write the 4-byte displacement;
/// [`CodeReloc::Arm64Call`] writes the word offset into the low 26 bits of the `BL` at the site.
/// Any other kind names a Cranelift target this sink never lowers for.
fn patch(
    region: &mut [u8],
    base: usize,
    placed: &Placed,
    reloc: &Reloc,
    target: usize,
) -> Result<(), InstallError> {
    let site = base + placed.offset + reloc.offset as usize;
    match reloc.kind {
        CodeReloc::Abs8 => {
            let value = absolute(target, reloc.addend)?;
            *field::<WORD>(region, placed, reloc)? = (value as u64).to_le_bytes();
        }
        CodeReloc::Abs4 => {
            let value = absolute(target, reloc.addend)?;
            let value = u32::try_from(value).map_err(|_| InstallError::OutOfRange)?;
            *field::<ABS4_WIDTH>(region, placed, reloc)? = value.to_le_bytes();
        }
        CodeReloc::X86PCRel4 | CodeReloc::X86CallPCRel4 | CodeReloc::X86CallPLTRel4 => {
            let value = displacement(target, reloc.addend, site)?;
            let value = i32::try_from(value).map_err(|_| InstallError::OutOfRange)?;
            *field::<PCREL4_WIDTH>(region, placed, reloc)? = value.to_le_bytes();
        }
        CodeReloc::Arm64Call => {
            let word = arm64_word(target, reloc.addend, site)?;
            let instruction = field::<INSN_WIDTH>(region, placed, reloc)?;
            let old = u32::from_le_bytes(*instruction);
            let new = (old & !ARM64_CALL_MASK) | (word as u32 & ARM64_CALL_MASK);
            *instruction = new.to_le_bytes();
        }
        kind => return Err(InstallError::UnsupportedReloc(kind)),
    }
    Ok(())
}

#[cfg(target_arch = "aarch64")]
unsafe extern "C" {
    /// Compiler-runtime flush of the instruction cache over `[start, end)`.
    fn __clear_cache(start: *mut libc::c_void, end: *mut libc::c_void);
}

/// Make freshly written code visible to instruction fetch. AArch64 has no coherent instruction
/// cache, so its code range is flushed; x86-64 keeps the two coherent and needs nothing.
#[cfg(target_arch = "aarch64")]
fn clear_icache(start: *mut u8, len: usize) {
    // SAFETY: `start .. start + len` is code of this process that `Installed` maps; the runtime
    // flushes that range and reads nothing from it.
    unsafe { __clear_cache(start.cast(), start.wrapping_add(len).cast()) }
}

/// See the AArch64 version: x86-64 keeps the instruction cache coherent with data writes.
#[cfg(not(target_arch = "aarch64"))]
fn clear_icache(_start: *mut u8, _len: usize) {}
