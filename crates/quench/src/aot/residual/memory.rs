//! A residual program run in this process: the functions a residual image would hold
//! (`lower::functions`), compiled for executable memory, linked in one mapping beside the data
//! they address, with the edge rows this process's own (`host`), then called. Default mode runs
//! a script so when the analysis keeps it (`run`), before any engine starts: the run is the
//! image's, without its build and link.
//!
//! The linked mapping is kept in the compile cache, keyed by the build (whose edge rows sit at
//! fixed addresses: the executable is not position independent), the processor's features, the
//! script's path and its text. Every image is linked at `IMAGE_BASE`, so a later run maps the
//! entry's file there and calls it: no specialization, analysis or compile. A script the
//! analysis does not keep leaves an empty entry, so later runs go to the engine at once.
use super::host;
use super::lower;
use crate::host::compile_cache::CompileCache;
use quench_layers::engine::closed_code::ir::TargetIsa;
use quench_layers::engine::{
    NATIVE_DATA_NAMESPACE, NATIVE_FUNCTION_NAMESPACE, NativeData, NativeFunction,
};
use quench_runtime::vm::jit_backend::code_sites::{CodeSites, site_table};
use quench_runtime::vm::jit_backend::relocatable_code::RelocatableCode;
use quench_runtime::vm::jit_backend::{NativeCompileRejection, compile_function};
use std::path::Path;

/// The alignment of each function in the mapping.
const FUNCTION_ALIGNMENT: usize = 16;
/// Where every image is linked and mapped. The edge rows are direct (rel32) calls into this
/// non-PIE executable, which sits near `0x20_0000`, so the image must lie within 2 GiB of it.
/// This address is clear of the executable and of its `brk` heap, which grows up from the
/// executable's end. A mapping that cannot take this address falls back elsewhere and declines.
const IMAGE_BASE: usize = 0x6000_0000;
/// The bytes after an image's code and data: the offset of its writable records (`NativeData::writable`, a closed
/// program's static storage), then the entry's offset.
const TRAILER_BYTES: usize = 2 * std::mem::size_of::<u64>();
/// The page an image's protection changes at: its writable records start on one and end before the trailer's.
use quench_alloc::PAGE_BYTES;
/// The trailer's words, counted back from its end: the writable records' offset, then the entry's.
const WRITABLE_WORD: usize = 2;
const ENTRY_WORD: usize = 1;
/// The name of the cache's residual images (`CompileCache::entry`).
const CACHE_NAME: &str = "residual-image";
/// The `cpuid` leaf whose feature bits the cached code depends on (the basic features).
const CPUID_BASIC_LEAF: u32 = 1;
/// The `cpuid` leaf whose feature bits the cached code depends on (the extended features).
const CPUID_EXTENDED_LEAF: u32 = 7;

/// Runs the script `entry` with `arguments` (`process.argv.slice(2)`) as its residual program:
/// its exit status, or `None` where the analysis does not keep it (the engine runs it then).
pub(crate) fn run(entry: &Path, arguments: &[String]) -> Option<i32> {
    if !cfg!(target_arch = "x86_64") {
        return None;
    }
    let source = std::fs::read_to_string(entry).ok()?;
    let path = std::fs::canonicalize(entry).ok()?.display().to_string();
    let processor = processor_features().to_string();
    let slot = CompileCache::from_environment().entry(CACHE_NAME, &[&processor, &path, &source]);
    let main = match slot
        .as_ref()
        .map_or(Cached::Absent, |slot| cached(slot.path()))
    {
        Cached::Program(main) => main,
        Cached::Declined => return None,
        Cached::Absent => {
            let built = build(&source, &path);
            if let (Err(reason), true) = (&built, quench_runtime::trace::Channel::AotLanes.on()) {
                eprintln!("QUENCH_RESIDUAL declined: {reason}");
            }
            // An image linked away from `IMAGE_BASE` (the address was taken) runs only here.
            match (&slot, &built) {
                (Some(slot), Ok(image)) if image.base as usize == IMAGE_BASE => {
                    slot.store(image.bytes())
                }
                (Some(slot), Err(_)) => slot.store(&[]),
                _ => {}
            }
            built.ok()?.entry()
        }
    };
    release_compiler_pages();
    host::set_arguments(arguments);
    // SAFETY: `main` is a linked entry, `() -> i32` on this ISA's calling convention.
    Some(unsafe { std::mem::transmute::<usize, unsafe extern "C" fn() -> i32>(main)() })
}

/// Returns the compiler's freed heap and code pages before the image runs: the image never touches
/// them again, so they leave the resident set before its data comes in. The image's edge rows
/// refault the pages they use.
fn release_compiler_pages() {
    crate::host::resident_pages::release_at_collection(true);
    quench_alloc::release_empty_pages();
    quench_alloc::release_scratch();
}

/// The script `source` at `path` as its residual image, linked and sealed at `IMAGE_BASE`.
fn build(source: &str, path: &str) -> Result<Mapping, String> {
    let module = crate::host::shared_vm::commonjs::source_kind(Path::new(path))?
        == quench_runtime::SourceKind::Module;
    // No build-time run proves standard input the sole pending source here (`strict::Outcome::Waits`).
    let (functions, records, sites, isa) = super::kinds::lowered(
        || super::specialized_source(source, path, module),
        false,
        |program, analysis| {
            // The analysis's code pages are not run again: they leave before code generation's come in.
            release_compiler_pages();
            let isa =
                quench_runtime::vm::jit_backend::target_isa().ok_or("no ISA for this processor")?;
            let (functions, records, sites, _) = lower::functions(program, analysis, path, &*isa)?;
            Ok((functions, records, sites, isa))
        },
    )?;
    link(functions, records, sites, &*isa)
}

/// What the cache holds for a script.
enum Cached {
    /// Its image, mapped: the entry's address.
    Program(usize),
    /// An empty entry: the analysis does not keep the script.
    Declined,
    /// No entry, or one that cannot be mapped.
    Absent,
}

/// The image in the cache file `path`, mapped executable at `IMAGE_BASE`.
fn cached(path: &Path) -> Cached {
    let Ok(file) = std::fs::File::open(path) else {
        return Cached::Absent;
    };
    let Ok(size) = file.metadata().map(|metadata| metadata.len() as usize) else {
        return Cached::Absent;
    };
    if size == 0 {
        return Cached::Declined;
    }
    if size < TRAILER_BYTES || !map_image(&file, size) {
        return Cached::Absent;
    }
    let [writable, offset] = trailer_words(size);
    let trailer = size - TRAILER_BYTES;
    if offset >= size || writable > trailer || (writable < trailer && writable % PAGE_BYTES != 0) {
        return Cached::Absent;
    }
    if !unseal_records(writable, trailer) {
        return Cached::Absent;
    }
    Cached::Program(IMAGE_BASE + offset)
}

/// Maps the `size` bytes of cache file `file` read-only and executable at `IMAGE_BASE`, where nothing else lies; whether
/// it did (a mapping that takes another address declines).
fn map_image(file: &std::fs::File, size: usize) -> bool {
    use std::os::fd::AsRawFd;
    // SAFETY: a private read-only mapping of a whole file at an address nothing else holds
    // (`MAP_FIXED_NOREPLACE` fails rather than replace one); entries are replaced by rename,
    // never written in place.
    let base = unsafe {
        libc::mmap(
            IMAGE_BASE as *mut libc::c_void,
            size,
            libc::PROT_READ | libc::PROT_EXEC,
            libc::MAP_PRIVATE | libc::MAP_FIXED_NOREPLACE,
            file.as_raw_fd(),
            0,
        )
    };
    base as usize == IMAGE_BASE
}

/// The mapping's trailer words, counted back from its end: the writable records' offset, then the entry's.
fn trailer_words(size: usize) -> [usize; 2] {
    // SAFETY: the trailer, the mapping's last two words.
    [WRITABLE_WORD, ENTRY_WORD].map(|word| unsafe {
        std::ptr::read_unaligned(
            (IMAGE_BASE + size - word * std::mem::size_of::<u64>()) as *const u64,
        )
    } as usize)
}

/// Makes the writable records' pages (from `writable` up to the trailer's `trailer`) private and writable, copied on
/// write and never written to the file; whether it did (nothing to make is done).
fn unseal_records(writable: usize, trailer: usize) -> bool {
    // SAFETY: pages inside the mapping just made.
    writable >= trailer
        || unsafe {
            libc::mprotect(
                (IMAGE_BASE + writable) as *mut libc::c_void,
                trailer - writable,
                libc::PROT_READ | libc::PROT_WRITE,
            )
        } == 0
}

/// The features of this processor that the code may use (`cpuid` leaves 1 and 7), which a
/// cached image was compiled for.
fn processor_features() -> u64 {
    #[cfg(target_arch = "x86_64")]
    {
        use std::hash::{Hash, Hasher};
        let (basic, extended) = (
            std::arch::x86_64::__cpuid(CPUID_BASIC_LEAF),
            std::arch::x86_64::__cpuid_count(CPUID_EXTENDED_LEAF, 0),
        );
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        (
            basic.ecx,
            basic.edx,
            extended.ebx,
            extended.ecx,
            extended.edx,
        )
            .hash(&mut hasher);
        hasher.finish()
    }
    #[cfg(not(target_arch = "x86_64"))]
    0
}

/// One function's code and where it lands in the mapping.
struct Placed {
    index: usize,
    code: RelocatableCode,
    sites: CodeSites,
    offset: usize,
}

/// The program laid out: each import's address, each definition's code and offset, each data
/// record's offset, the mapping's size and the entry's index.
struct Layout {
    addresses: Vec<u64>,
    placed: Vec<Placed>,
    data: Vec<usize>,
    size: usize,
    main: Option<usize>,
}

/// Compiles and links `functions` and `records` into one executable mapping: the entry.
fn link(
    functions: Vec<NativeFunction>,
    mut records: Vec<NativeData>,
    sites: Option<usize>,
    isa: &dyn TargetIsa,
) -> Result<Mapping, String> {
    let mut layout = compile(functions, isa)?;
    let site_addresses = write_site_table(&mut records, sites, &layout);
    let records = &records[..];
    let (writable, trailer) = place_records(records, &mut layout);
    let mapping = Mapping::new(trailer + TRAILER_BYTES)?;
    for place in &layout.placed {
        layout.addresses[place.index] = mapping.address(place.offset);
    }
    for (record, at) in records.iter().zip(&layout.data) {
        mapping.write(*at, &record.bytes);
    }
    write_addresses(records, &layout, &mapping)?;
    if let Some(table) = sites.and_then(|at| layout.data.get(at)) {
        for (offset, function) in &site_addresses {
            let address = layout.addresses[*function as usize];
            mapping.write(table + *offset as usize, &address.to_ne_bytes());
        }
    }
    relocate_code(&layout, &mapping)?;
    let main = layout.addresses[layout.main.ok_or("no main")?] - mapping.address(0);
    mapping.write(trailer, &(writable as u64).to_ne_bytes());
    mapping.write(trailer + std::mem::size_of::<u64>(), &main.to_ne_bytes());
    mapping.seal(writable..trailer)?;
    Ok(mapping)
}

/// Writes the site table (`jit_backend::code_sites`) of the placed functions into the record `sites` names, its bytes
/// now; the functions' addresses are returned, to be written once the code is placed.
fn write_site_table(
    records: &mut [NativeData],
    sites: Option<usize>,
    layout: &Layout,
) -> Vec<(u32, u32)> {
    match sites.and_then(|at| records.get_mut(at)) {
        Some(record) => {
            let functions: Vec<(u32, CodeSites)> = layout
                .placed
                .iter()
                .map(|place| (place.index as u32, place.sites.clone()))
                .collect();
            let (bytes, addresses) = site_table(&functions);
            record.bytes = bytes;
            addresses
        }
        None => Vec::new(),
    }
}

/// Places the records after the code: the read-only ones, then the writable ones on pages of their own up to the
/// trailer's page. Returns the writable records' offset and the trailer's.
fn place_records(records: &[NativeData], layout: &mut Layout) -> (usize, usize) {
    layout.data = vec![0; records.len()];
    place_each(records, layout, false);
    // An image with no writable record keeps every page sealed: its writable range is empty, at the trailer.
    let unit = if records.iter().any(|record| record.writable) {
        PAGE_BYTES
    } else {
        std::mem::size_of::<u64>()
    };
    layout.size = layout.size.next_multiple_of(unit);
    let writable = layout.size;
    place_each(records, layout, true);
    (writable, layout.size.next_multiple_of(unit))
}

/// Places each record of the `writable` kind after the mapping's size so far, at its alignment.
fn place_each(records: &[NativeData], layout: &mut Layout, writable: bool) {
    for (index, record) in records
        .iter()
        .enumerate()
        .filter(|(_, record)| record.writable == writable)
    {
        let at = layout
            .size
            .next_multiple_of(record.alignment.max(1) as usize);
        layout.size = at + record.bytes.len();
        layout.data[index] = at;
    }
}

/// Writes each placed function's code, its relocations resolved against the mapping.
fn relocate_code(layout: &Layout, mapping: &Mapping) -> Result<(), String> {
    for place in &layout.placed {
        let linked =
            place.code.link(
                mapping.address(place.offset),
                |namespace, key| match namespace {
                    NATIVE_FUNCTION_NAMESPACE => layout.addresses.get(key as usize).copied(),
                    NATIVE_DATA_NAMESPACE => {
                        layout.data.get(key as usize).map(|at| mapping.address(*at))
                    }
                    _ => None,
                },
            )?;
        mapping.write(place.offset, &linked);
    }
    Ok(())
}

/// Writes each record's function addresses (a dispatch table's entries) and record addresses (the root table's
/// starts and ends) at their offsets, as the system linker resolves them in an image file.
fn write_addresses(
    records: &[NativeData],
    layout: &Layout,
    mapping: &Mapping,
) -> Result<(), String> {
    for (record, at) in records.iter().zip(&layout.data) {
        for entry in &record.function_addresses {
            let address = layout
                .addresses
                .get(entry.function as usize)
                .copied()
                .ok_or("a record's address of no function")?;
            mapping.write(at + entry.offset as usize, &address.to_ne_bytes());
        }
        for entry in &record.data_addresses {
            let target = layout
                .data
                .get(entry.data as usize)
                .ok_or("a record's address of no record")?;
            let address = mapping.address(*target).wrapping_add_signed(entry.addend);
            mapping.write(at + entry.offset as usize, &address.to_ne_bytes());
        }
    }
    Ok(())
}

/// Compiles each definition and places it after the last, resolving each import to its edge row.
fn compile(functions: Vec<NativeFunction>, isa: &dyn TargetIsa) -> Result<Layout, String> {
    let mut layout = Layout {
        addresses: vec![0; functions.len()],
        placed: Vec::new(),
        data: Vec::new(),
        size: 0,
        main: None,
    };
    for (index, function) in functions.into_iter().enumerate() {
        match function {
            NativeFunction::Import { name, .. } => {
                layout.addresses[index] =
                    host::edge(&name).ok_or("an edge row this process lacks")? as u64
            }
            NativeFunction::Definition { name, function } => {
                let (code, sites) = compile_function(function, isa, None, |compiled, function| {
                    let code = RelocatableCode::extract(compiled, function)
                        .ok_or(NativeCompileRejection::Relocations)?;
                    let sites =
                        CodeSites::of(compiled).ok_or(NativeCompileRejection::Relocations)?;
                    Ok((code, sites))
                })
                .map_err(|_| "a function Cranelift rejects")?;
                let offset = layout.size.next_multiple_of(FUNCTION_ALIGNMENT);
                layout.size = offset + code.code.len();
                layout.main = layout.main.or((name == "main").then_some(index));
                layout.placed.push(Placed {
                    index,
                    code,
                    sites,
                    offset,
                });
            }
            NativeFunction::Code(_) => return Err("precompiled code".into()),
        }
    }
    Ok(layout)
}

/// A private mapping written, then sealed executable; it lives as long as the process.
struct Mapping {
    base: *mut u8,
    size: usize,
}

impl Mapping {
    fn new(size: usize) -> Result<Self, String> {
        // SAFETY: fresh private anonymous mappings at addresses nothing else holds.
        let map = |at: usize, fixed: i32| unsafe {
            libc::mmap(
                at as *mut libc::c_void,
                size,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_PRIVATE | libc::MAP_ANONYMOUS | fixed,
                -1,
                0,
            )
        };
        // `IMAGE_BASE` where it is free; anywhere otherwise (valgrind places mappings itself).
        let base = match map(IMAGE_BASE, libc::MAP_FIXED_NOREPLACE) {
            libc::MAP_FAILED => map(0, 0),
            base => base,
        };
        if base == libc::MAP_FAILED {
            return Err("no memory for the program's code".into());
        }
        Ok(Self {
            base: base.cast(),
            size,
        })
    }

    /// The entry's address: the offset the image's trailer holds.
    fn entry(&self) -> usize {
        let bytes = self.bytes();
        let trailer = bytes[bytes.len() - std::mem::size_of::<u64>()..]
            .try_into()
            .unwrap_or_default();
        self.base as usize + u64::from_ne_bytes(trailer) as usize
    }

    /// The whole image, trailer included.
    fn bytes(&self) -> &[u8] {
        // SAFETY: the mapping, readable for the life of the process.
        unsafe { std::slice::from_raw_parts(self.base, self.size) }
    }

    fn address(&self, offset: usize) -> u64 {
        self.base as u64 + offset as u64
    }

    fn write(&self, offset: usize, bytes: &[u8]) {
        // SAFETY: the layout keeps every write inside the mapping, which is still writable.
        unsafe {
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), self.base.add(offset), bytes.len())
        };
    }

    /// Makes the mapping executable and read-only, but for the pages of its writable records (`writable`), which
    /// stay readable and writable.
    fn seal(&self, writable: std::ops::Range<usize>) -> Result<(), String> {
        // SAFETY: the whole mapping, which this owns, then pages inside it.
        let sealed = unsafe {
            libc::mprotect(
                self.base.cast(),
                self.size,
                libc::PROT_READ | libc::PROT_EXEC,
            )
        } == 0
            && (writable.is_empty()
                || unsafe {
                    libc::mprotect(
                        self.base.add(writable.start).cast(),
                        writable.len(),
                        libc::PROT_READ | libc::PROT_WRITE,
                    )
                } == 0);
        if sealed {
            Ok(())
        } else {
            Err("the program's code cannot be made executable".into())
        }
    }
}
