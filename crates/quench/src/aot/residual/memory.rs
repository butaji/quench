//! A residual program run in this process: the functions a residual image would hold
//! (`lower::functions`), compiled for executable memory, linked in one mapping beside the data
//! they address, with the edge rows this process's own (`host`), then called. Default mode runs
//! a script so when the analysis keeps it (`run`), before any engine starts. Every run builds
//! and links its image: nothing is kept across runs.
use super::body_compile::Compiled;
use super::host;
use super::lower;
use quench_layers::engine::{
    NATIVE_DATA_NAMESPACE, NATIVE_FUNCTION_NAMESPACE, NativeData, NativeFunction,
};
use quench_runtime::vm::jit_backend::code_sites::{CodeSites, site_table};
use quench_runtime::vm::jit_backend::relocatable_code::{
    RelocatableCode, VENEER_BYTES, Veneers, veneers_at,
};
use std::path::Path;

#[path = "memory/mapping.rs"]
mod mapping;
use mapping::{Mapping, MappingPlan};

/// The least alignment of each function in the mapping; a function whose code requires more (an aligned loop header,
/// `body_compile::Compiled::alignment`) is placed at that.
const FUNCTION_ALIGNMENT: usize = 16;
/// Runs the script `entry` with `arguments` (`process.argv.slice(2)`) as its residual program:
/// its exit status, or `None` where the analysis does not keep it (the engine runs it then).
pub(crate) fn run(entry: &Path, arguments: &[String]) -> Option<i32> {
    if super::fallback::restarted() {
        return None;
    }
    let source = std::fs::read_to_string(entry).ok()?;
    let path = std::fs::canonicalize(entry).ok()?.display().to_string();
    let main = match build(&source, &path) {
        Ok(main) => main,
        Err(_) => {
            return None;
        }
    };
    release_compiler_pages();
    Some(super::fallback::call(main, arguments))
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
    // Standard input is never proved the sole pending source here, and the engine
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
            let define = |index, name, function| {
                super::body_compile::compiled(&mut splicer, index, name, function, &*isa)
            };
            let (imports, compiled, records, sites, _) =
                lower::functions(program, analysis, path, &*isa, define)?;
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

/// Where one data record lands in the mapping: its region (`writable`) and byte offset.
#[derive(Clone, Copy, Default)]
struct DataSlot {
    writable: bool,
    offset: usize,
}

/// The program laid out: each import's address, each definition's code and offset, each data
/// record's slot, the veneers' span, the mapping's code/RO size and the entry's index.
struct Layout {
    addresses: Vec<u64>,
    placed: Vec<Placed>,
    data: Vec<DataSlot>,
    size: usize,
    veneers_offset: usize,
    veneers_bytes: usize,
    code_end: usize,
    main: Option<usize>,
}

/// Links the laid-out program and `records` into executable memory: the entry's address.
fn link(
    mut layout: Layout,
    mut records: Vec<NativeData>,
    sites: Option<usize>,
) -> Result<usize, String> {
    let site_addresses = write_site_bytes(&layout, &mut records, sites);
    let records = &records[..];
    let plan = layout_records(&mut layout, records);
    let mapping = Mapping::new(&plan)?;
    let main_index = layout.main.ok_or("no main")?;
    let mut main = 0usize;
    let code_end = layout.code_end;
    mapping.populate(code_end, |mapped| {
        populate_mapping(&mut layout, records, sites, &site_addresses, mapped)?;
        main = layout.addresses[main_index] as usize;
        Ok(())
    })?;
    Ok(main)
}

/// Places read-only records in the executable region and plans writable record placement.
fn layout_records(layout: &mut Layout, records: &[NativeData]) -> MappingPlan {
    layout.data = vec![DataSlot::default(); records.len()];
    place_records(&mut layout.data, records, false, &mut layout.size);
    writable_plan(&mut layout.data, records, &mut layout.size)
}

#[cfg(target_vendor = "apple")]
fn writable_plan(slots: &mut [DataSlot], records: &[NativeData], exec_end: &mut usize) -> MappingPlan {
    let mut writable_size = 0;
    place_records(slots, records, true, &mut writable_size);
    MappingPlan {
        exec_size: *exec_end,
        writable_size,
    }
}

#[cfg(not(target_vendor = "apple"))]
fn writable_plan(slots: &mut [DataSlot], records: &[NativeData], size: &mut usize) -> MappingPlan {
    let unit = if records.iter().any(|record| record.writable) {
        quench_runtime::vm::jit_backend::code_memory::page_bytes()
    } else {
        std::mem::size_of::<u64>()
    };
    *size = size.next_multiple_of(unit);
    let writable_start = *size;
    place_records(slots, records, true, size);
    let end = size.next_multiple_of(unit);
    MappingPlan {
        exec_size: end,
        writable_range: writable_start..end,
    }
}

/// Places the records of one writability after `*size`, each at its alignment.
fn place_records(
    slots: &mut [DataSlot],
    records: &[NativeData],
    writable: bool,
    size: &mut usize,
) {
    for (index, record) in records
        .iter()
        .enumerate()
        .filter(|(_, record)| record.writable == writable)
    {
        let at = size.next_multiple_of(record.alignment.max(1) as usize);
        *size = at + record.bytes.len();
        slots[index] = DataSlot {
            writable,
            offset: at,
        };
    }
}

/// Writes records, addresses, site table, code, and far-call veneers into `mapping`.
fn populate_mapping(
    layout: &mut Layout,
    records: &[NativeData],
    sites: Option<usize>,
    site_addresses: &[(u32, u32)],
    mapping: &mut Mapping,
) -> Result<(), String> {
    for place in &layout.placed {
        layout.addresses[place.index] = mapping.address(false, place.offset);
    }
    for (record, slot) in records.iter().zip(&layout.data) {
        mapping.write(slot.writable, slot.offset, &record.bytes);
    }
    write_addresses(records, layout, mapping)?;
    write_site_table(layout, sites, site_addresses, mapping);
    link_code(layout, mapping)
}

/// Writes the site table's bytes into its record (`jit_backend::code_sites`), returning each entry's offset and function,
/// whose addresses are written once the code is placed.
fn write_site_bytes(
    layout: &Layout,
    records: &mut [NativeData],
    sites: Option<usize>,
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

/// Writes each function's address into the site table's record, where the layout placed one.
fn write_site_table(
    layout: &Layout,
    sites: Option<usize>,
    site_addresses: &[(u32, u32)],
    mapping: &Mapping,
) {
    if let Some(slot) = sites.and_then(|at| layout.data.get(at)) {
        for (offset, function) in site_addresses {
            let address = layout.addresses[*function as usize];
            mapping.write(
                slot.writable,
                slot.offset + *offset as usize,
                &address.to_ne_bytes(),
            );
        }
    }
}

/// Links each placed function's code against the addresses of the functions and of the records,
/// emitting local veneers for out-of-range AArch64 direct calls.
fn link_code(layout: &Layout, mapping: &mut Mapping) -> Result<(), String> {
    let data_addresses: Vec<u64> = layout
        .data
        .iter()
        .map(|slot| mapping.address(slot.writable, slot.offset))
        .collect();
    let place_addresses: Vec<u64> = layout
        .placed
        .iter()
        .map(|place| mapping.address(false, place.offset))
        .collect();
    let veneers_base = mapping.address(false, layout.veneers_offset);
    let exec = mapping.code_slice_mut(layout.code_end);
    let (code_out, veneer_out) = exec.split_at_mut(layout.veneers_offset);
    let mut veneers = veneers_at(veneers_base, veneer_out);
    let mut seen = Vec::new();
    for (place, &address) in layout.placed.iter().zip(&place_addresses) {
        let linked = place.code.link_through(
            address,
            |namespace, key| resolve_symbol(namespace, key, &layout.addresses, &data_addresses),
            |target| cached_veneer(&mut seen, &mut veneers, target),
        )?;
        code_out[place.offset..place.offset + linked.len()].copy_from_slice(&linked);
    }
    Ok(())
}

fn resolve_symbol(
    namespace: u32,
    key: u32,
    addresses: &[u64],
    data_addresses: &[u64],
) -> Option<u64> {
    match namespace {
        NATIVE_FUNCTION_NAMESPACE => addresses.get(key as usize).copied(),
        NATIVE_DATA_NAMESPACE => data_addresses.get(key as usize).copied(),
        _ => None,
    }
}

fn cached_veneer(seen: &mut Vec<(u64, u64)>, veneers: &mut Veneers<'_>, target: u64) -> u64 {
    if let Some(&(_, stub)) = seen.iter().find(|&&(dst, _)| dst == target) {
        return stub;
    }
    let stub = veneers.emit(target);
    seen.push((target, stub));
    stub
}

/// Writes each record's function addresses (a dispatch table's entries) and record addresses (the root table's
/// starts and ends) at their offsets, as the system linker resolves them in an image file.
fn write_addresses(
    records: &[NativeData],
    layout: &Layout,
    mapping: &Mapping,
) -> Result<(), String> {
    for (record, slot) in records.iter().zip(&layout.data) {
        for entry in &record.function_addresses {
            let address = layout
                .addresses
                .get(entry.function as usize)
                .copied()
                .ok_or("a record's address of no function")?;
            mapping.write(
                slot.writable,
                slot.offset + entry.offset as usize,
                &address.to_ne_bytes(),
            );
        }
        for entry in &record.data_addresses {
            let target = layout
                .data
                .get(entry.data as usize)
                .ok_or("a record's address of no record")?;
            let address = mapping
                .address(target.writable, target.offset)
                .wrapping_add_signed(entry.addend);
            mapping.write(
                slot.writable,
                slot.offset + entry.offset as usize,
                &address.to_ne_bytes(),
            );
        }
    }
    Ok(())
}

/// The program placed: each import resolved to its edge row, each compiled definition after the last,
/// followed by AArch64 far-call veneers where needed.
fn lay_out(imports: Vec<NativeFunction>, compiled: Vec<Compiled>) -> Result<Layout, String> {
    let addresses = edge_addresses(imports, compiled.len())?;
    let mut layout = Layout {
        addresses,
        placed: Vec::new(),
        data: Vec::new(),
        size: 0,
        veneers_offset: 0,
        veneers_bytes: 0,
        code_end: 0,
        main: None,
    };
    for Compiled {
        index,
        name,
        code,
        sites,
        alignment,
    } in compiled
    {
        let offset = layout
            .size
            .next_multiple_of(alignment.max(FUNCTION_ALIGNMENT));
        layout.size = offset + code.code.len();
        layout.main = layout
            .main
            .or_else(|| (name == lower::ENGINE_ENTRY).then_some(index));
        layout.placed.push(Placed {
            index,
            code,
            sites,
            offset,
        });
    }
    finish_code_layout(&mut layout);
    Ok(layout)
}

fn finish_code_layout(layout: &mut Layout) {
    let bytes = veneer_bytes(&layout.placed);
    if bytes > 0 {
        layout.size = layout.size.next_multiple_of(VENEER_BYTES);
    }
    layout.veneers_offset = layout.size;
    layout.veneers_bytes = bytes;
    layout.size += bytes;
    layout.code_end = layout.size;
}

fn veneer_bytes(placed: &[Placed]) -> usize {
    if !cfg!(target_arch = "aarch64") {
        return 0;
    }
    let mut targets: Vec<(u32, u32, i64)> = placed
        .iter()
        .flat_map(|place| place.code.relocations.iter())
        .filter(|reloc| reloc.is_arm64_call())
        .map(|reloc| (reloc.namespace, reloc.key, reloc.addend))
        .collect();
    targets.sort_unstable();
    targets.dedup();
    targets.len() * VENEER_BYTES
}

/// The address of each declaration: the imports' edge rows, then a zero for each of the `definitions` placed after.
fn edge_addresses(imports: Vec<NativeFunction>, definitions: usize) -> Result<Vec<u64>, String> {
    let mut addresses = Vec::with_capacity(imports.len() + definitions);
    for import in imports {
        let NativeFunction::Import { name, .. } = import else {
            return Err("a definition among the imports".into());
        };
        addresses.push(
            host::edge(&name).ok_or_else(|| format!("an edge row this process lacks: {name}"))?
                as u64,
        );
    }
    addresses.resize(addresses.len() + definitions, 0);
    Ok(addresses)
}
