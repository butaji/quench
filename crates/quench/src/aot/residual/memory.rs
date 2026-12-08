//! A residual program run in this process: the functions a residual image would hold
//! (`lower::functions`), compiled for executable memory, linked in one mapping beside the data
//! they address, with the edge rows this process's own (`host`), then called. Default mode runs
//! a script so when the analysis keeps it (`run`), before any engine starts. Every run builds
//! and links its image: nothing is kept across runs.
use super::body_compile::Compiled;
use super::host;
use super::lower;
use quench_layers::engine::{
    NativeData, NativeFunction, NATIVE_DATA_NAMESPACE, NATIVE_FUNCTION_NAMESPACE,
};
use quench_runtime::vm::jit_backend::code_sites::{site_table, CodeSites};
use quench_runtime::vm::jit_backend::relocatable_code::RelocatableCode;
use std::path::Path;

/// The least alignment of each function in the mapping; a function whose code requires more (an aligned loop header,
/// `body_compile::Compiled::alignment`) is placed at that.
const FUNCTION_ALIGNMENT: usize = 16;
/// Where every image is linked and mapped. The edge rows are direct (rel32) calls into this
/// non-PIE executable, which sits near `0x20_0000`, so the image must lie within 2 GiB of it.
/// This address is clear of the executable and of its `brk` heap, which grows up from the
/// executable's end. A mapping that cannot take this address falls back elsewhere and declines.
const IMAGE_BASE: usize = 0x6000_0000;
/// The page an image's protection changes at: its writable records start on one.
use quench_alloc::PAGE_BYTES;
/// Runs the script `entry` with `arguments` (`process.argv.slice(2)`) as its residual program:
/// its exit status, or `None` where the analysis does not keep it (the engine runs it then).
pub(crate) fn run(entry: &Path, arguments: &[String]) -> Option<i32> {
    // The engine's run after a failed check (`fallback::quench_restart`) runs the program itself.
    if !cfg!(target_arch = "x86_64") || std::env::var_os(super::fallback::RESTARTED).is_some() {
        std::env::remove_var(super::fallback::RESTARTED);
        return None;
    }
    let source = std::fs::read_to_string(entry).ok()?;
    let path = std::fs::canonicalize(entry).ok()?.display().to_string();
    let main = match build(&source, &path) {
        Ok(main) => main,
        Err(reason) => {
            if quench_runtime::trace::Channel::AotLanes.on() {
                eprintln!("QUENCH_RESIDUAL declined: {reason}");
            }
            return None;
        }
    };
    release_compiler_pages();
    host::set_arguments(arguments);
    // SAFETY: `main` is a linked entry, `() -> i32` on this ISA's calling convention.
    let status = unsafe { std::mem::transmute::<usize, unsafe extern "C" fn() -> i32>(main)() };
    super::fallback::release();
    Some(status)
}

/// Returns the compiler's freed heap and code pages before the image runs: the image never touches
/// them again, so they leave the resident set before its data comes in. The image's edge rows
/// refault the pages they use.
pub(super) fn release_compiler_pages() {
    crate::host::resident_pages::release_at_collection(true);
    quench_alloc::release_empty_pages();
    quench_alloc::release_scratch();
}

/// The script `source` at `path` as its residual image, linked and sealed: its entry's address.
fn build(source: &str, path: &str) -> Result<usize, String> {
    let module = crate::host::shared_vm::commonjs::source_kind(Path::new(path))?
        == quench_runtime::SourceKind::Module;
    // No build-time run proves standard input the sole pending source here (`strict::Outcome::Waits`), and the engine
    // runs the program again where an assumed fact fails (`fallback`).
    let (imports, compiled, records, sites) = super::kinds::lowered(
        || super::specialized_source(source, path, module),
        super::kinds::Host::Engine,
        |program, analysis| {
            // The analysis's code pages are not run again: they leave before code generation's come in.
            release_compiler_pages();
            let isa =
                quench_runtime::vm::jit_backend::target_isa().ok_or("no ISA for this processor")?;
            // Each definition is compiled as it is emitted and its IR dropped: the build holds machine code, never
            // the whole program's IR.
            let mut splicer = quench_layers::engine::LeafSplicer::new(&*isa);
            let define = |index, name, function| super::body_compile::compiled(&mut splicer, index, name, function, &*isa);
            let (imports, compiled, records, sites, _) = lower::functions(program, analysis, path, &*isa, define)?;
            Ok((imports, compiled, records, sites))
        },
    )?;
    link(lay_out(imports, compiled)?, records, sites)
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

/// Links the laid-out program and `records` into one executable mapping: the entry's address.
fn link(mut layout: Layout, mut records: Vec<NativeData>, sites: Option<usize>) -> Result<usize, String> {
    // The site table (`jit_backend::code_sites`): its bytes now, each function's address once the code is placed.
    let site_addresses = match sites.and_then(|at| records.get_mut(at)) {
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
    };
    let records = &records[..];
    // The read-only records after the code, then the writable ones on pages of their own up to the trailer's page.
    layout.data = vec![0; records.len()];
    let place = |layout: &mut Layout, writable: bool| {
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
    };
    place(&mut layout, false);
    // An image with no writable record keeps every page sealed: its writable range is empty, at the end.
    let unit = if records.iter().any(|record| record.writable) {
        PAGE_BYTES
    } else {
        std::mem::size_of::<u64>()
    };
    layout.size = layout.size.next_multiple_of(unit);
    let writable = layout.size;
    place(&mut layout, true);
    let end = layout.size.next_multiple_of(unit);
    let mapping = Mapping::new(end)?;
    if quench_runtime::trace::Channel::AotIr.on() {
        eprintln!("QUENCH_TRACE aot-ir: mapped at {:#x}", mapping.address(0));
    }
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
    let main = layout.addresses[layout.main.ok_or("no main")?] as usize;
    mapping.seal(writable..end)?;
    Ok(main)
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

/// The program placed: each import resolved to its edge row, each compiled definition after the last.
fn lay_out(imports: Vec<NativeFunction>, compiled: Vec<Compiled>) -> Result<Layout, String> {
    let addresses = edge_addresses(imports, compiled.len())?;
    let mut layout = Layout { addresses, placed: Vec::new(), data: Vec::new(), size: 0, main: None };
    for Compiled { index, name, code, sites, alignment } in compiled {
        let offset = layout.size.next_multiple_of(alignment.max(FUNCTION_ALIGNMENT));
        layout.size = offset + code.code.len();
        layout.main = layout.main.or((name == "main").then_some(index));
        if quench_runtime::trace::Channel::AotIr.on() {
            eprintln!("QUENCH_TRACE aot-ir: placed {name} at {offset:#x} for {:#x}", code.code.len());
        }
        layout.placed.push(Placed { index, code, sites, offset });
    }
    Ok(layout)
}

/// The address of each declaration: the imports' edge rows, then a zero for each of the `definitions` placed after.
fn edge_addresses(imports: Vec<NativeFunction>, definitions: usize) -> Result<Vec<u64>, String> {
    let mut addresses = Vec::with_capacity(imports.len() + definitions);
    for import in imports {
        let NativeFunction::Import { name, .. } = import else {
            return Err("a definition among the imports".into());
        };
        addresses.push(host::edge(&name).ok_or_else(|| format!("an edge row this process lacks: {name}"))? as u64);
    }
    addresses.resize(addresses.len() + definitions, 0);
    Ok(addresses)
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
