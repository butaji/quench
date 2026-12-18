//! ELF64 shared objects as the loader maps them. The header and program headers come from the
//! file; the PT_LOAD segments are placed inside one reserved span, so the image is contiguous
//! as `ld.so` lays it out, and the final protections apply only after relocation.

use libc::{c_int, c_void, Elf64_Phdr};
use std::{
    ffi::CStr,
    fs,
    io,
    os::unix::fs::FileExt,
    os::unix::io::AsRawFd,
    ptr::null_mut,
};

/// The size of the ELF64 file header.
const EHDR_SIZE: usize = 64;
/// The size of one ELF64 program header record.
const PHDR_SIZE: usize = std::mem::size_of::<Elf64_Phdr>();
const ELF_MAGIC: &[u8] = b"\x7fELF";

/// The system's page size.
pub(super) fn page_size() -> usize {
    // SAFETY: sysconf with a valid name has no preconditions.
    let size = unsafe { libc::sysconf(libc::_SC_PAGESIZE) };
    usize::try_from(size).unwrap_or(4096)
}

/// `value` rounded down to a page boundary.
pub(super) fn page_down(value: usize) -> usize {
    value & !(page_size() - 1)
}

/// `value` rounded up to a page boundary.
pub(super) fn page_up(value: usize) -> usize {
    (value + page_size() - 1) & !(page_size() - 1)
}

/// The C library's message for `code`, worded as `strerror` words it.
pub(super) fn strerror(code: c_int) -> String {
    // SAFETY: strerror returns a pointer to a static NUL-terminated message.
    unsafe { CStr::from_ptr(libc::strerror(code)) }
        .to_string_lossy()
        .into_owned()
}

/// The message for an I/O error, as the C library words its errno.
pub(super) fn io_message(error: &io::Error) -> String {
    error.raw_os_error().map_or_else(|| error.to_string(), strerror)
}

/// The failure to open `text`, as `dlopen` reports it.
pub(super) fn open_failure(text: &str, error: &io::Error) -> String {
    format!("{text}: cannot open shared object file: {}", io_message(error))
}

/// Reads as many bytes at `offset` as the file holds, up to `buffer.len()`.
fn read_available(file: &fs::File, buffer: &mut [u8], offset: u64) -> io::Result<usize> {
    let mut filled = 0;
    while filled < buffer.len() {
        match file.read_at(&mut buffer[filled..], offset + filled as u64)? {
            0 => break,
            count => filled += count,
        }
    }
    Ok(filled)
}

/// The little-endian `u16` at `offset` of `bytes`.
fn u16_at(bytes: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes([bytes[offset], bytes[offset + 1]])
}

/// The little-endian `u64` at `offset` of `bytes`.
fn u64_at(bytes: &[u8], offset: usize) -> u64 {
    let mut word = [0u8; 8];
    word.copy_from_slice(&bytes[offset..offset + 8]);
    u64::from_le_bytes(word)
}

/// The error `dlopen` reports for a file that is not a loadable x86_64 shared object.
fn invalid_header(path: &str) -> String {
    format!("{path}: invalid ELF header")
}

/// Checks the identification and the type and machine fields of the file header.
fn check_identity(header: &[u8], path: &str) -> Result<(), String> {
    if !header.starts_with(ELF_MAGIC) {
        return Err(invalid_header(path));
    }
    match header[4] {
        libc::ELFCLASS64 => {}
        libc::ELFCLASS32 => return Err(format!("{path}: wrong ELF class: ELFCLASS32")),
        _ => return Err(invalid_header(path)),
    }
    let (kind, machine) = (u16_at(header, 16), u16_at(header, 18));
    if kind == libc::ET_EXEC {
        return Err(format!("{path}: cannot dynamically load executable"));
    }
    if kind != libc::ET_DYN || machine != libc::EM_X86_64 {
        return Err(invalid_header(path));
    }
    Ok(())
}

/// Reads one program header record from its file bytes.
fn read_phdr(bytes: &[u8]) -> Elf64_Phdr {
    // SAFETY: `bytes` holds one complete record of plain integers, and the read is unaligned.
    unsafe { std::ptr::read_unaligned(bytes.as_ptr().cast::<Elf64_Phdr>()) }
}

/// The program headers of the object in `file`, after checking its file header.
pub(super) fn read_program_headers(file: &fs::File, path: &str) -> Result<Vec<Elf64_Phdr>, String> {
    let mut header = [0u8; EHDR_SIZE];
    let read = read_available(file, &mut header, 0)
        .map_err(|error| format!("{path}: {}", io_message(&error)))?;
    if read < EHDR_SIZE {
        return Err(format!("{path}: file too short"));
    }
    check_identity(&header, path)?;
    let phoff = u64_at(&header, 32);
    let (phentsize, phnum) = (u16_at(&header, 54) as usize, u16_at(&header, 56) as usize);
    if phentsize != PHDR_SIZE {
        return Err(invalid_header(path));
    }
    let mut table = vec![0u8; phnum * PHDR_SIZE];
    let read = read_available(file, &mut table, phoff)
        .map_err(|error| format!("{path}: {}", io_message(&error)))?;
    if read < table.len() {
        return Err(format!("{path}: file too short"));
    }
    Ok(table.chunks_exact(PHDR_SIZE).map(read_phdr).collect())
}

/// One object's image: the reserved span its segments occupy, and the bias that places
/// virtual address zero. The span is unmapped when the image is dropped.
pub(super) struct Mapping {
    pub(super) bias: usize,
    base: usize,
    span: usize,
}

impl Mapping {
    /// Reserves `span` bytes of inaccessible address space for an image whose lowest
    /// segment address is `low`.
    fn reserve(low: usize, span: usize, path: &str) -> Result<Mapping, String> {
        // SAFETY: an anonymous mapping at a kernel-chosen address overlaps no existing memory.
        let base = unsafe {
            libc::mmap(
                null_mut(),
                span,
                libc::PROT_NONE,
                libc::MAP_PRIVATE | libc::MAP_ANONYMOUS,
                -1,
                0,
            )
        };
        check_mapped(base, path)?;
        let base = base as usize;
        Ok(Mapping {
            bias: base.wrapping_sub(low),
            base,
            span,
        })
    }

    /// Whether `address` lies inside this object's image.
    pub(super) fn contains(&self, address: usize) -> bool {
        (self.base..self.base + self.span).contains(&address)
    }

    /// The first and one-past-last addresses of this object's image.
    pub(super) fn range(&self) -> (usize, usize) {
        (self.base, self.base + self.span)
    }
}

impl Drop for Mapping {
    fn drop(&mut self) {
        // SAFETY: the span was reserved by `reserve` and no reference into it outlives the object.
        unsafe { libc::munmap(self.base as *mut c_void, self.span) };
    }
}

/// Fails with the `dlopen` message when a mapping call returned `MAP_FAILED`.
fn check_mapped(mapped: *mut c_void, path: &str) -> Result<(), String> {
    if mapped == libc::MAP_FAILED {
        return Err(format!("{path}: failed to map segment from shared object"));
    }
    Ok(())
}

/// Maps `length` bytes of `file` from `offset` over the reserved span at `address`.
fn map_file(file: &fs::File, address: usize, length: usize, offset: usize, path: &str) -> Result<(), String> {
    // SAFETY: MAP_FIXED replaces pages of this object's own reserved span only, and the file
    // descriptor is open for the duration of the call.
    let mapped = unsafe {
        libc::mmap(
            address as *mut c_void,
            length,
            libc::PROT_READ | libc::PROT_WRITE,
            libc::MAP_PRIVATE | libc::MAP_FIXED,
            file.as_raw_fd(),
            offset as libc::off_t,
        )
    };
    check_mapped(mapped, path)
}

/// Maps zeroed anonymous memory over the reserved span at `address`.
fn map_anonymous(address: usize, length: usize, path: &str) -> Result<(), String> {
    // SAFETY: MAP_FIXED replaces pages of this object's own reserved span only.
    let mapped = unsafe {
        libc::mmap(
            address as *mut c_void,
            length,
            libc::PROT_READ | libc::PROT_WRITE,
            libc::MAP_PRIVATE | libc::MAP_ANONYMOUS | libc::MAP_FIXED,
            -1,
            0,
        )
    };
    check_mapped(mapped, path)
}

/// Zeroes `length` bytes at `address`, the tail of a segment's last file page.
fn zero_tail(address: usize, length: usize) {
    // SAFETY: the bytes lie in the read-write file page mapped for the same segment.
    unsafe { std::ptr::write_bytes(address as *mut u8, 0, length) };
}

/// Maps one PT_LOAD segment at `bias`: its file pages, the zeroed tail of its last page, and
/// anonymous pages for the rest of its memory.
fn map_load(file: &fs::File, bias: usize, load: &Elf64_Phdr, path: &str) -> Result<(), String> {
    let page = page_size();
    let (offset, vaddr) = (load.p_offset as usize, load.p_vaddr as usize);
    if (offset ^ vaddr) & (page - 1) != 0 {
        return Err(format!("{path}: ELF load command address/offset not page-aligned"));
    }
    let start = bias + vaddr;
    let (filesz, memsz) = (load.p_filesz as usize, load.p_memsz as usize);
    let file_end = start + filesz;
    if filesz > 0 {
        let file_offset = page_down(offset);
        let length = page_up(offset + filesz) - file_offset;
        map_file(file, page_down(start), length, file_offset, path)?;
        if memsz > filesz {
            zero_tail(file_end, page_up(file_end) - file_end);
        }
    }
    let anon_start = if filesz > 0 { page_up(file_end) } else { page_up(start) };
    let anon_end = page_up(start + memsz);
    if anon_end > anon_start {
        map_anonymous(anon_start, anon_end - anon_start, path)?;
    }
    Ok(())
}

/// Reserves the span of `phdrs`' PT_LOAD segments and maps each of them.
pub(super) fn map_segments(file: &fs::File, phdrs: &[Elf64_Phdr], path: &str) -> Result<Mapping, String> {
    let loads: Vec<&Elf64_Phdr> = phdrs.iter().filter(|ph| ph.p_type == libc::PT_LOAD).collect();
    if loads.is_empty() {
        return Err(format!("{path}: object file has no loadable segments"));
    }
    let low = loads.iter().map(|ph| page_down(ph.p_vaddr as usize)).min().unwrap_or(0);
    let high = loads
        .iter()
        .map(|ph| page_up((ph.p_vaddr + ph.p_memsz) as usize))
        .max()
        .unwrap_or(low);
    let mapping = Mapping::reserve(low, high - low, path)?;
    for load in loads {
        map_load(file, mapping.bias, load, path)?;
    }
    Ok(mapping)
}

/// The memory protection a segment's flags request.
fn protection_of(flags: u32) -> c_int {
    let mut protection = 0;
    if flags & libc::PF_R != 0 {
        protection |= libc::PROT_READ;
    }
    if flags & libc::PF_W != 0 {
        protection |= libc::PROT_WRITE;
    }
    if flags & libc::PF_X != 0 {
        protection |= libc::PROT_EXEC;
    }
    protection
}

/// Applies `protection` to the pages from `low` up to `high`, when there are any.
fn protect_range(low: usize, high: usize, protection: c_int, path: &str) -> Result<(), String> {
    if high <= low {
        return Ok(());
    }
    // SAFETY: the range lies inside this object's own image, which the loader owns.
    let status = unsafe { libc::mprotect(low as *mut c_void, high - low, protection) };
    if status != 0 {
        return Err(format!(
            "{path}: cannot apply additional memory protection after relocation"
        ));
    }
    Ok(())
}

/// Applies the final protections of the segments, then makes the RELRO range read-only.
pub(super) fn protect(mapping: &Mapping, phdrs: &[Elf64_Phdr], path: &str) -> Result<(), String> {
    for load in phdrs.iter().filter(|ph| ph.p_type == libc::PT_LOAD) {
        let start = mapping.bias + load.p_vaddr as usize;
        let high = page_up(start + load.p_memsz as usize);
        protect_range(page_down(start), high, protection_of(load.p_flags), path)?;
    }
    for relro in phdrs.iter().filter(|ph| ph.p_type == libc::PT_GNU_RELRO) {
        let start = mapping.bias + relro.p_vaddr as usize;
        let high = page_down(start + relro.p_memsz as usize);
        protect_range(page_down(start), high, libc::PROT_READ, path)?;
    }
    Ok(())
}
