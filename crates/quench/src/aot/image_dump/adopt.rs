//! Where an image carries its dumps and a start maps them back: `append` writes them after the
//! image's code, with a trailer naming each, and `adopt` maps one of them where the image runs.

use super::*;

/// Appends `dumps` (`finish`'s, one per saved run) to the image at `path`, with the trailer
/// `adopt` finds them by.
pub(crate) fn append(path: &std::path::Path, dumps: &[Dump]) -> Result<(), String> {
    use std::io::Write;
    let mut file = std::fs::OpenOptions::new()
        .append(true)
        .open(path)
        .map_err(|error| error.to_string())?;
    let mut at = file
        .metadata()
        .map_err(|error| error.to_string())?
        .len()
        .next_multiple_of(PAGE as u64);
    file.set_len(at).map_err(|error| error.to_string())?;
    let mut trailer = Vec::new();
    put(&mut trailer, dumps.len() as u64);
    let mut pool = std::collections::HashMap::new();
    for dump in dumps {
        let bytes = dump.encode(at, &mut pool);
        file.write_all(&bytes).map_err(|error| error.to_string())?;
        put(&mut trailer, at);
        put(&mut trailer, bytes.len() as u64);
        at += bytes.len() as u64;
    }
    let length = trailer.len() as u64 + TRAILER_FOOTER_BYTES as u64;
    put(&mut trailer, length);
    trailer.extend_from_slice(&TRAILER_MAGIC);
    file.write_all(&trailer).map_err(|error| error.to_string())
}

/// Whether this start may map a dump: it runs under the configuration the dump was made in.
pub(crate) fn adoptable() -> bool {
    ["QUENCH_DEV", "QUENCH_TRACE", "NODE_OPTIONS", DUMP_VARIABLE]
        .iter()
        .all(|name| std::env::var_os(name).is_none())
}

/// The runtime and entry of saved run `wait`, mapped from the dump this image carries; none
/// where it carries none, or any of its addresses is taken, which leaves the process as it was.
pub(crate) fn adopt(wait: usize) -> Option<*mut u8> {
    adopt_from(std::path::Path::new("/proc/self/exe"), wait)
}

/// `adopt` from the dumps `path` ends with (`append`), which this binary made.
pub(crate) fn adopt_from(path: &std::path::Path, wait: usize) -> Option<*mut u8> {
    // The dump's thread-local words, and every word naming them, are the fixed worker's.
    if !adoptable()
        || !(quench_alloc::FIXED_STACK_BASE as u64..ARENA_BASE).contains(&thread_pointer())
    {
        return None;
    }
    let image = File::open(path).ok()?;
    let offset = dump_offset(&image, wait)?;
    let mut prefix = [0u8; HEADER_PREFIX_BYTES];
    image.read_exact_at(&mut prefix, offset).ok()?;
    let header_length = u64::from_le_bytes(prefix[HEADER_LENGTH_FIELD].try_into().ok()?) as usize;
    let first = read_header(&image, offset, header_length)?;
    let header = Header::parse(&first).ok()?;
    if header.wait != wait as u64 {
        return None;
    }
    map_dump(&image, &header, &first)?;
    quench_alloc::resume_fixed_space(header.fixed_next as usize);
    Some(header.root as *mut u8)
}

/// The file offset of dump `wait`, which the trailer at the image's end names.
fn dump_offset(image: &File, wait: usize) -> Option<u64> {
    let length = image.metadata().ok()?.len();
    let mut tail = [0u8; TRAILER_FOOTER_BYTES];
    image
        .read_exact_at(&mut tail, length.checked_sub(TRAILER_FOOTER_BYTES as u64)?)
        .ok()?;
    if tail[DUMP_WORD_BYTES..] != TRAILER_MAGIC {
        return None;
    }
    let trailer_length = u64::from_le_bytes(tail[..DUMP_WORD_BYTES].try_into().ok()?);
    let mut trailer = vec![0u8; trailer_length.checked_sub(TRAILER_FOOTER_BYTES as u64)? as usize];
    image
        .read_exact_at(&mut trailer, length.checked_sub(trailer_length)?)
        .ok()?;
    let mut at = 0;
    let count = take(&trailer, &mut at).ok()?;
    if wait as u64 >= count {
        return None;
    }
    at += wait * TRAILER_ENTRY_BYTES;
    take(&trailer, &mut at).ok()
}

/// The header of the dump at `offset`, `header_length` bytes long, read into fresh capacity: the
/// header and its patches lie in the dump's first pages, before its runs, and zeroing first would
/// cost more than the read.
fn read_header(image: &File, offset: u64, header_length: usize) -> Option<Vec<u8>> {
    use std::os::fd::AsRawFd;
    let mut first = Vec::<u8>::with_capacity(header_length);
    // SAFETY: `pread` writes at most `header_length` bytes into the spare capacity.
    let read = unsafe {
        libc::pread(
            image.as_raw_fd(),
            first.as_mut_ptr().cast(),
            header_length,
            offset as libc::off_t,
        )
    };
    if read != header_length as isize {
        return None;
    }
    // SAFETY: `pread` initialized all `header_length` bytes.
    unsafe { first.set_len(header_length) };
    Some(first)
}

/// Maps the dump's regions, runs, statics and thread-local words into this process, and protects
/// its regions. None where an address is taken or a run does not map or copy: the mappings made
/// so far are undone.
fn map_dump(image: &File, header: &Header, first: &[u8]) -> Option<()> {
    let mut mapped: Vec<(u64, u64)> = Vec::new();
    if !map_regions(header, &mut mapped) {
        return None;
    }
    if !map_runs(image, header, &mapped) {
        return None;
    }
    protect_regions(header);
    copy_initial_values(header, first);
    Some(())
}

/// Maps each run of `header` at its address, from the image file or from `image`'s own bytes, and
/// returns whether every one mapped and copied. A failure undoes the `mapped` regions.
fn map_runs(image: &File, header: &Header, mapped: &[(u64, u64)]) -> bool {
    use std::os::fd::AsRawFd;
    let fd = image.as_raw_fd();
    // SAFETY: the dump was made by this binary (it is part of its file), so its arena, regions
    // and words are this binary's state at the same addresses; nothing maps over a taken range.
    unsafe {
        for &(address, length, place, from_file) in &header.runs {
            let copied = if from_file {
                libc::mmap(
                    address as *mut libc::c_void,
                    length,
                    libc::PROT_READ | libc::PROT_WRITE,
                    libc::MAP_PRIVATE | libc::MAP_FIXED,
                    fd,
                    place as libc::off_t,
                ) as u64
                    == address
            } else {
                image
                    .read_exact_at(
                        std::slice::from_raw_parts_mut(address as *mut u8, length),
                        place as u64,
                    )
                    .is_ok()
            };
            if !copied {
                unmap_all(mapped);
                return false;
            }
        }
    }
    true
}

/// Sets each region of `header` to its protection.
fn protect_regions(header: &Header) {
    // SAFETY: the regions were mapped by `map_regions` at these addresses.
    unsafe {
        for &(start, length, protection) in &header.regions {
            libc::mprotect(
                start as *mut libc::c_void,
                length as usize,
                protection as libc::c_int,
            );
        }
    }
}

/// Copies the static and thread-local initial values of `header` from the dump's `first` bytes.
fn copy_initial_values(header: &Header, first: &[u8]) {
    // SAFETY: the static addresses are mapped by `map_regions`, and the thread-local ranges lie
    // below this thread's pointer, in its block.
    unsafe {
        for (address, range) in &header.statics {
            std::ptr::copy_nonoverlapping(
                first[range.clone()].as_ptr(),
                *address as *mut u8,
                range.len(),
            );
        }
        let tp = thread_pointer();
        for (below, range) in &header.tls {
            std::ptr::copy_nonoverlapping(
                first[range.clone()].as_ptr(),
                (tp - below) as *mut u8,
                range.len(),
            );
        }
    }
}

/// Maps `header`'s regions at their addresses, anonymous and readable and writable, each
/// recorded in `mapped`. False where an address is taken: the regions made so far are undone.
fn map_regions(header: &Header, mapped: &mut Vec<(u64, u64)>) -> bool {
    for &(start, length, _) in &header.regions {
        // SAFETY: an anonymous mapping at the dump's address, which `MAP_FIXED_NOREPLACE` never replaces.
        let at = unsafe {
            libc::mmap(
                start as *mut libc::c_void,
                length as usize,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_PRIVATE
                    | libc::MAP_ANONYMOUS
                    | libc::MAP_NORESERVE
                    | libc::MAP_FIXED_NOREPLACE,
                -1,
                0,
            )
        };
        if at as u64 != start {
            if at != libc::MAP_FAILED {
                // SAFETY: unmaps the mapping this call made at another address.
                unsafe { libc::munmap(at, length as usize) };
            }
            unmap_all(mapped);
            return false;
        }
        mapped.push((start, length));
    }
    true
}

/// Unmaps each of `mapped`'s mappings.
fn unmap_all(mapped: &[(u64, u64)]) {
    for &(start, length) in mapped {
        // SAFETY: each range is a mapping `map_regions` made in this process.
        unsafe { libc::munmap(start as *mut libc::c_void, length as usize) };
    }
}
