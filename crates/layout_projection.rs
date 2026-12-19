//! Derive the constant-data layout from the code layout. A pre-link (`--print-map` and
//! `--emit-relocs`) gives every input section's address and every relocation. A constant
//! input section ranks by the earliest hot function that references it, and a constant section
//! that another constant section points to inherits that rank one step later. The output is an
//! OVERWRITE_SECTIONS script that lists the ranked input sections in rank order.
#[path = "layout_elf.rs"]
mod layout_elf;
#[path = "layout_early.rs"]
mod early;
#[path = "layout_publish.rs"]
mod publish;
#[path = "layout_rank.rs"]
mod rank;
#[path = "layout_selector.rs"]
mod selector;
#[path = "quench-symbols/src/hex.rs"]
mod hex;

use early::EarlySelectors;
use hex::hex;
use layout_elf::Elf;
#[cfg(test)]
pub use publish::publish_image;
use rank::{code_ranks, constant_ranks, hot_ranks, references, Rank};
#[cfg(test)]
use selector::MERGED_CONSTANTS;
use selector::{push_region, ClauseKey, Region, SectionOwner};
use std::{
    collections::{HashMap, HashSet},
    env,
    fmt::Write as FmtWrite,
    fs,
    io::{self, Read},
};

/// The build script is already an executable for the host running the linker.
pub fn project_if_requested() {
    let mut args = env::args_os().skip(1);
    match args.next().as_deref() {
        Some(mode) if mode == "--publish-image" => publish::run_publish_cli(&mut args),
        Some(mode) if mode == "--project-data" => project_from_cli(&mut args),
        _ => return,
    }
}

fn project_from_cli(args: &mut impl Iterator<Item = std::ffi::OsString>) -> ! {
    let order = fs::read_to_string(args.next().expect("hot function order")).expect("read order");
    let elf = fs::read(args.next().expect("pre-linked executable")).expect("read executable");
    let discard_unwind =
        env::var_os("QUENCH_DISCARD_UNWIND").as_deref() == Some(std::ffi::OsStr::new("1"));
    let mut map = String::new();
    io::stdin().read_to_string(&mut map).expect("read LLD map");
    print!(
        "{}",
        project_with_discard(&map, &order, &elf, discard_unwind).expect("project constant layout")
    );
    std::process::exit(0);
}

/// An input section of the output: its address range, name, and parsed map owner.
#[derive(Debug, PartialEq, Eq)]
struct Input<'a> {
    start: u64,
    size: u64,
    name: &'a str,
    owner: Option<SectionOwner<'a>>,
}

#[allow(dead_code)]
fn project(map: &str, order: &str, elf_bytes: &[u8]) -> Result<String, String> {
    project_with_discard(map, order, elf_bytes, false)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum EarlyAnchor {
    ExceptTable,
    RelaDyn,
    Inline,
}

fn early_anchor(elf: &Elf, discard_unwind: bool) -> EarlyAnchor {
    if !discard_unwind && elf.sections.iter().any(|section| section.name == ".gcc_except_table") {
        EarlyAnchor::ExceptTable
    } else if elf.sections.iter().any(|section| section.name == ".rela.dyn") {
        EarlyAnchor::RelaDyn
    } else {
        EarlyAnchor::Inline
    }
}

fn project_with_discard(
    map: &str,
    order: &str,
    elf_bytes: &[u8],
    discard_unwind: bool,
) -> Result<String, String> {
    let mut inputs = map_inputs(map);
    inputs.sort_by_key(|input| input.start);
    let elf = Elf::parse(elf_bytes)?;
    let symbols = elf.symbols()?;
    let hot = hot_ranks(order);
    let code = code_ranks(&inputs, &symbols, &hot);
    let edges = references(&inputs, &elf.relocations()?, &symbols, &elf.sections);
    let ranks = constant_ranks(&inputs, &code, &edges);
    let bounds = PhaseBounds::from_hot(&hot);
    let anchor = early_anchor(&elf, discard_unwind);
    let early = early::early_owners(&inputs, &code, bounds);
    Ok(script(
        &inputs,
        &ranks,
        &unique_names(&inputs),
        bounds,
        &early,
        anchor,
    ))
}

/// The input sections of an LLD map. Linker-generated pools have no selector, and a TLS
/// template's address aliases the section after it, so neither occupies its address.
fn map_inputs(map: &str) -> Vec<Input<'_>> {
    map.lines()
        .filter_map(map_row)
        .filter(|input| input.start != 0 && input.size != 0 && !input.name.starts_with(".tbss"))
        .collect()
}

/// An LLD map row: VMA, LMA and size in hex, alignment, then `archive(member):(section)`.
fn map_row(line: &str) -> Option<Input<'_>> {
    let (columns, name) = line.trim_end().strip_suffix(')')?.rsplit_once(":(")?;
    if columns.ends_with("<internal>") {
        return None;
    }
    let mut fields = columns.split_ascii_whitespace();
    let start = hex(fields.next()?)?;
    let _load_address = fields.next()?;
    let size = hex(fields.next()?)?;
    Some(Input { start, size, name, owner: SectionOwner::from_columns(columns) })
}

/// The input whose range contains `address`, from inputs sorted by start.
fn containing(inputs: &[Input], address: u64) -> Option<usize> {
    let index = inputs.partition_point(|input| input.start <= address).checked_sub(1)?;
    (address < inputs[index].start + inputs[index].size).then_some(index)
}

/// The names that occur once in the map. A name shared by many objects (`.rodata.str1.1`,
/// `.rodata.cst16`) names a merged pool, so it stays with the catch-all.
fn unique_names<'a>(inputs: &[Input<'a>]) -> HashSet<&'a str> {
    let mut count: HashMap<&str, usize> = HashMap::new();
    for input in inputs {
        *count.entry(input.name).or_default() += 1;
    }
    count
        .into_iter()
        .filter(|&(_, occurrences)| occurrences == 1)
        .map(|(name, _)| name)
        .collect()
}

const INIT_PREFIX: &str =
    "SECTIONS { .init : { KEEP(*(.init)) } .fini : { KEEP(*(.fini)) } } INSERT BEFORE .text;\n";

const HEADER: &str = "OVERWRITE_SECTIONS {
.quench.demand_pf : { KEEP(*(.text.quench_demand_pf)) *libc.a:libc_sigaction.o(.text .text.*) }
";

const TEXT_TAIL: &str = "*(EXCLUDE_FILE(*libc.a:*) .text .text.*) }
.quench.libc_cold ALIGN(4096) : { __quench_libc_cold_start = .; *libc.a:*(.text .text.*) __quench_libc_cold_end = .; }
.plt : { *(.plt) }
";

/// Phase-end markers delimiting Start, Run, Compile, Boot, and Realm in the code order.
const START_END: &str = "quench_pages_registered";
const RUN_END: &str = "quench_run_text_end";
const COMPILE_END: &str = "quench_compile_text_end";
const BOOT_END: &str = "quench_boot_text_end";

/// One OS page (4 KiB): sections larger than this trail smaller ranked data and sit after
/// `BOOTSTRAP_CONSTANTS_END` so large jump tables and lookup tables never dilute startup constants.
const PAGE_BYTES: u64 = 4 * 1024;
/// Distinct rank count below which small sections emit one clause per rank across objects.
const EXACT_RANK_LIMIT: usize = 24;
/// Early Run bucket caps ahead of `BOOTSTRAP_CONSTANTS_END` and `Compile`/`Boot`/`Realm`.
const EARLY_RUN_BUCKETS_RODATA: usize = 12;
const EARLY_RUN_BUCKETS_RELRO: usize = 8;
/// Front-loaded byte budgets for `Band::Run` clauses (8 KiB -> 16 KiB -> 64 KiB -> 128 KiB).
const RUN_BUCKET_BUDGETS: [u64; 23] = [
    8 * 1024, 8 * 1024, 8 * 1024, 8 * 1024, 8 * 1024, 8 * 1024, 8 * 1024, 8 * 1024,
    16 * 1024, 16 * 1024, 16 * 1024, 16 * 1024, 16 * 1024, 16 * 1024, 16 * 1024, 16 * 1024,
    64 * 1024, 64 * 1024, 64 * 1024, 64 * 1024,
    128 * 1024, 128 * 1024, 128 * 1024,
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Band { Start, Run, Compile, Boot, Realm }

#[derive(Clone, Copy)]
struct PhaseBounds {
    start: Option<u64>,
    run: u64,
    compile: u64,
    boot: u64,
}

impl PhaseBounds {
    fn from_hot(hot: &HashMap<&str, u64>) -> Self {
        let run = hot.get(RUN_END).copied().unwrap_or(u64::MAX);
        Self {
            start: hot.get(START_END).copied().filter(|&end| end < run),
            run,
            compile: hot.get(COMPILE_END).copied().unwrap_or(u64::MAX),
            boot: hot.get(BOOT_END).copied().unwrap_or(u64::MAX),
        }
    }

    fn band(self, hot: u64) -> Band {
        if self.start.is_some_and(|end| hot <= end) {
            Band::Start
        } else if hot < self.run {
            Band::Run
        } else if hot < self.compile {
            Band::Compile
        } else if hot < self.boot {
            Band::Boot
        } else {
            Band::Realm
        }
    }
}

/// The script: each constant region lists separate `*( ... )` clauses per rank/phase bucket (so
/// LLD respects rank order across object files), placing large blobs after small data.
fn is_stencils_rodata(input: &Input<'_>) -> bool {
    input.name.starts_with(".rodata")
        && matches!(
            input.owner,
            Some(SectionOwner::Archive { archive, .. }) if archive.starts_with("libquench_stencils")
        )
}

fn ranked_indices<'a>(
    inputs: &[Input<'a>],
    ranks: &[Option<Rank>],
    unique: &HashSet<&str>,
) -> Vec<(usize, ClauseKey<'a>)> {
    let mut ranked: Vec<(usize, ClauseKey<'a>)> = (0..inputs.len())
        .filter_map(|i| {
            if is_stencils_rodata(&inputs[i]) {
                return None;
            }
            let key = ClauseKey::for_section(inputs[i].name, inputs[i].owner, unique)?;
            ranks[i].map(|_| (i, key))
        })
        .collect();
    ranked.sort_by_key(|&(i, _)| (ranks[i], inputs[i].start));
    let mut seen = HashSet::new();
    ranked.retain(|&(_, key)| seen.insert(key));
    ranked
}

fn clause_bytes<'a>(inputs: &[Input<'a>], unique: &HashSet<&str>) -> HashMap<ClauseKey<'a>, u64> {
    let mut totals = HashMap::new();
    for input in inputs {
        if let Some(key) = ClauseKey::for_section(input.name, input.owner, unique) {
            *totals.entry(key).or_default() += input.size;
        }
    }
    totals
}

fn early_inline<'a>(region: Region, early: &'a EarlySelectors, anchor: EarlyAnchor) -> &'a str {
    match region {
        Region::Relocated => &early.relro,
        Region::Constant if anchor == EarlyAnchor::Inline => &early.rodata,
        Region::Constant => "",
    }
}

fn init_script(early: &EarlySelectors, anchor: EarlyAnchor) -> (bool, String, String) {
    let mut overwrite = String::from(HEADER);
    overwrite.push_str(".text : { ");
    if !early.text.is_empty() {
        writeln!(overwrite, "{}", early.text).unwrap();
    }
    overwrite.push_str(TEXT_TAIL);
    if early.rodata.is_empty() || anchor == EarlyAnchor::Inline {
        return (false, String::new(), overwrite);
    }
    let mut out = String::new();
    match anchor {
        EarlyAnchor::ExceptTable => {
            writeln!(out, "SECTIONS {{ .quench.early : {{ {} }} }} INSERT BEFORE .gcc_except_table;", early.rodata).unwrap();
            out.push_str("SECTIONS {\n");
        }
        EarlyAnchor::RelaDyn => {
            writeln!(out, "SECTIONS {{\n.quench.early : {{ {} }}", early.rodata).unwrap();
        }
        EarlyAnchor::Inline => {}
    }
    (true, out, overwrite)
}

fn finish_script(anchor: EarlyAnchor, separate: bool, out: String, overwrite: String) -> String {
    if !separate {
        return format!("{INIT_PREFIX}{overwrite}}}\n");
    }
    let after = match anchor {
        EarlyAnchor::ExceptTable => "} INSERT AFTER .eh_frame;\n",
        EarlyAnchor::RelaDyn => "} INSERT AFTER .rela.dyn;\n",
        EarlyAnchor::Inline => "",
    };
    format!("{INIT_PREFIX}{out}{after}{overwrite}}}\n")
}

fn script(
    inputs: &[Input],
    ranks: &[Option<Rank>],
    unique: &HashSet<&str>,
    bounds: PhaseBounds,
    early: &EarlySelectors,
    anchor: EarlyAnchor,
) -> String {
    let (ranked, totals) = (ranked_indices(inputs, ranks, unique), clause_bytes(inputs, unique));
    let (separate, mut out, mut overwrite) = init_script(early, anchor);
    for region in Region::ALL {
        let (small, large) = partition_region(inputs, &ranked, &totals, region);
        let (small_prefix, small_tail) = bucket_small_split(inputs, ranks, &small, bounds, region);
        let (mut large_buckets, large_tail) =
            bucket_small_split(inputs, ranks, &large, bounds, region);
        large_buckets.extend(large_tail);
        let dst = if separate && region == Region::Constant { &mut out } else { &mut overwrite };
        push_region(
            dst,
            region,
            early_inline(region, early, anchor),
            &small_prefix,
            &small_tail,
            &large_buckets,
        );
    }
    finish_script(anchor, separate, out, overwrite)
}

fn partition_region<'a>(
    inputs: &[Input<'a>],
    ranked: &[(usize, ClauseKey<'a>)],
    totals: &HashMap<ClauseKey<'a>, u64>,
    region: Region,
) -> (Vec<(usize, ClauseKey<'a>)>, Vec<(usize, ClauseKey<'a>)>) {
    let (mut small, mut large) = (Vec::new(), Vec::new());
    for &(index, key) in ranked {
        if Region::of(inputs[index].name) != Some(region) {
            continue;
        }
        if key.owner.is_some() {
            if totals.get(&key).copied().unwrap_or(inputs[index].size) <= PAGE_BYTES {
                small.push((index, key));
            }
        } else if inputs[index].size <= PAGE_BYTES {
            small.push((index, key));
        } else {
            large.push((index, key));
        }
    }
    (small, large)
}

fn distinct_ranks(ranks: &[Option<Rank>], indices: &[(usize, ClauseKey<'_>)]) -> usize {
    let mut distinct = 0usize;
    let mut previous = None;
    for &(index, _) in indices {
        if previous != ranks[index] {
            distinct += 1;
            previous = ranks[index];
        }
    }
    distinct
}

fn bucket_small_split<'a>(
    inputs: &[Input<'a>],
    ranks: &[Option<Rank>],
    indices: &[(usize, ClauseKey<'a>)],
    bounds: PhaseBounds,
    region: Region,
) -> (Vec<Vec<ClauseKey<'a>>>, Vec<Vec<ClauseKey<'a>>>) {
    if distinct_ranks(ranks, indices) <= EXACT_RANK_LIMIT {
        (bucket_by_rank(ranks, indices), Vec::new())
    } else {
        bucket_by_phase_split(inputs, ranks, indices, bounds, region)
    }
}

fn bucket_by_rank<'a>(
    ranks: &[Option<Rank>],
    indices: &[(usize, ClauseKey<'a>)],
) -> Vec<Vec<ClauseKey<'a>>> {
    let mut buckets = Vec::new();
    let mut current = Vec::new();
    let mut previous = None;
    for &(index, key) in indices {
        if previous.is_some() && previous != ranks[index] {
            buckets.push(std::mem::take(&mut current));
        }
        previous = ranks[index];
        current.push(key);
    }
    if !current.is_empty() {
        buckets.push(current);
    }
    buckets
}

fn run_budget_buckets<'a>(
    inputs: &[Input<'a>],
    run_items: &[(usize, ClauseKey<'a>)],
) -> Vec<Vec<ClauseKey<'a>>> {
    let (mut buckets, mut current) = (Vec::new(), Vec::new());
    let (mut run_budget, mut bytes) = (0usize, 0u64);
    for &(index, key) in run_items {
        if RUN_BUCKET_BUDGETS.get(run_budget).is_some_and(|&cap| bytes >= cap) {
            buckets.push(std::mem::take(&mut current));
            bytes = 0;
            run_budget += 1;
        }
        current.push(key);
        bytes += inputs[index].size;
    }
    if !current.is_empty() {
        buckets.push(current);
    }
    buckets
}

fn band_keys<'a>(
    ranks: &[Option<Rank>],
    indices: &[(usize, ClauseKey<'a>)],
    bounds: PhaseBounds,
    target: Band,
) -> Vec<ClauseKey<'a>> {
    indices
        .iter()
        .filter(|&&(index, _)| bounds.band(ranks[index].expect("ranked section").hot) == target)
        .map(|&(_, key)| key)
        .collect()
}

fn bucket_by_phase_split<'a>(
    inputs: &[Input<'a>],
    ranks: &[Option<Rank>],
    indices: &[(usize, ClauseKey<'a>)],
    bounds: PhaseBounds,
    region: Region,
) -> (Vec<Vec<ClauseKey<'a>>>, Vec<Vec<ClauseKey<'a>>>) {
    let run_items: Vec<_> = indices
        .iter()
        .copied()
        .filter(|&(index, _)| bounds.band(ranks[index].expect("ranked section").hot) == Band::Run)
        .collect();
    let mut run_buckets = run_budget_buckets(inputs, &run_items);
    let early_limit = match region {
        Region::Constant => EARLY_RUN_BUCKETS_RODATA,
        Region::Relocated => EARLY_RUN_BUCKETS_RELRO,
    };
    let late_run = if run_buckets.len() > early_limit {
        run_buckets.split_off(early_limit)
    } else {
        Vec::new()
    };
    let mut prefix = Vec::new();
    let start = band_keys(ranks, indices, bounds, Band::Start);
    if !start.is_empty() {
        prefix.push(start);
    }
    prefix.extend(run_buckets);
    let mut tail = Vec::new();
    for band in [Band::Compile, Band::Boot, Band::Realm] {
        let items = band_keys(ranks, indices, bounds, band);
        if !items.is_empty() {
            tail.push(items);
        }
    }
    tail.extend(late_run);
    (prefix, tail)
}

#[cfg(test)]
#[path = "layout_projection_tests.rs"]
mod tests;
