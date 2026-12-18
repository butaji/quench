//! Derive the constant-data layout from the code layout. A pre-link (`--print-map` and
//! `--emit-relocs`) gives every input section's address and every relocation. A constant
//! input section ranks by the earliest hot function that references it, and a constant section
//! that another constant section points to inherits that rank one step later. The output is an
//! OVERWRITE_SECTIONS script that lists the ranked input sections in rank order.
#[path = "layout_elf.rs"]
mod layout_elf;
#[path = "layout_early.rs"]
mod early;
#[path = "layout_rank.rs"]
mod rank;
#[path = "quench-symbols/src/hex.rs"]
mod hex;

use hex::hex;
use layout_elf::Elf;
use rank::{code_ranks, constant_ranks, hot_ranks, references, Rank};
use std::{
    collections::{HashMap, HashSet},
    env,
    fmt::Write as FmtWrite,
    fs::{self, OpenOptions},
    io::{self, Read, Write as IoWrite},
    path::{Path, PathBuf},
};

/// The build script is already an executable for the host running the linker.
pub fn project_if_requested() {
    let mut args = env::args_os().skip(1);
    match args.next().as_deref() {
        Some(mode) if mode == "--publish-image" => {
            let source = args.next().map(PathBuf::from).expect("publish-image source");
            let destination = args.next().map(PathBuf::from).expect("publish-image destination");
            let staging = args.next().map(PathBuf::from).expect("publish-image staging path");
            if args.next().is_some() {
                eprintln!("publish-image: unexpected extra argument");
                std::process::exit(2);
            }
            match publish_image(&source, &destination, &staging) {
                Ok(()) => std::process::exit(0),
                Err(error) => {
                    eprintln!("publish-image: {error}");
                    std::process::exit(1);
                }
            }
        }
        Some(mode) if mode == "--project-data" => {}
        _ => return,
    }
    let order = fs::read_to_string(args.next().expect("hot function order")).expect("read order");
    let elf = fs::read(args.next().expect("pre-linked executable")).expect("read executable");
    let mut map = String::new();
    io::stdin().read_to_string(&mut map).expect("read LLD map");
    print!("{}", project(&map, &order, &elf).expect("project constant layout"));
    std::process::exit(0);
}

/// Publishes one linked executable with bounded writes, preserving its exact bytes and mode.
/// Large sequential writes can create large page-cache folios and raise startup RSS on this host.
/// `staging` must be unique and share a directory with `destination`, so rename is atomic.
pub fn publish_image(source: &Path, destination: &Path, staging: &Path) -> io::Result<()> {
    if source == destination || source == staging || destination == staging
        || destination.parent() != staging.parent()
    {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "invalid publication paths"));
    }
    let mut input = fs::File::open(source)?;
    let metadata = input.metadata()?;
    if !metadata.is_file() {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "source is not a regular file"));
    }
    let permissions = metadata.permissions();
    let mut output = OpenOptions::new().write(true).create_new(true).open(staging)?;
    let mut buffer = [0u8; FAULT_AROUND_BYTES as usize];
    let mut copied = 0u64;
    loop {
        let count = input.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        output.write_all(&buffer[..count])?;
        copied += count as u64;
    }
    if copied != metadata.len() {
        return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "source changed during publication"));
    }
    output.flush()?;
    output.set_permissions(permissions)?;
    drop(output);
    fs::rename(staging, destination)
}

/// An input section of the output: its address range and its exact name.
#[derive(Debug, PartialEq, Eq)]
struct Input<'a> {
    start: u64,
    size: u64,
    name: &'a str,
    early_owner: Option<LibcMember<'a>>,
}

/// A validated literal member of libc.a for an early read-only selector.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct LibcMember<'a>(&'a str);

impl<'a> LibcMember<'a> {
    fn from_columns(columns: &'a str) -> Option<Self> {
        let owner = columns.split_ascii_whitespace().last()?;
        let (archive, member) = owner.split_once('(')?;
        let member = member.strip_suffix(')')?;
        (archive.rsplit('/').next() == Some("libc.a") && literal_member(member))
            .then_some(Self(member))
    }

    fn selector(self) -> String {
        format!("*libc.a:{}(.rodata .rodata.*)", self.0)
    }
}

fn literal_bytes(name: &str, allow_hyphen: bool) -> bool {
    !name.is_empty()
        && name.bytes().all(|byte| {
            byte.is_ascii_alphanumeric()
                || matches!(byte, b'.' | b'_' | b'$')
                || (allow_hyphen && byte == b'-')
        })
}

/// The constant output sections whose input sections the projection orders.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Region {
    Relocated,
    Constant,
}

impl Region {
    /// Claim RELRO first, as the trained script did.
    const ALL: [Self; 2] = [Self::Relocated, Self::Constant];

    fn section(self) -> &'static str {
        match self {
            Self::Constant => ".rodata",
            Self::Relocated => ".data.rel.ro",
        }
    }

    fn of(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|region| name.starts_with(region.section()))
    }
}

fn project(map: &str, order: &str, elf_bytes: &[u8]) -> Result<String, String> {
    let mut inputs = map_inputs(map);
    inputs.sort_by_key(|input| input.start);
    let elf = Elf::parse(elf_bytes)?;
    let symbols = elf.symbols()?;
    let hot = hot_ranks(order);
    let code = code_ranks(&inputs, &symbols, &hot);
    let edges = references(&inputs, &elf.relocations()?, &symbols, &elf.sections);
    let ranks = constant_ranks(&inputs, &code, &edges);
    let bounds = PhaseBounds::from_hot(&hot);
    let has_early_anchor = elf.sections.iter().any(|section| section.name == ".gcc_except_table");
    let early = if has_early_anchor {
        early::early_owners(&inputs, &code, bounds)
    } else {
        String::new()
    };
    Ok(script(
        &inputs,
        &ranks,
        &unique_names(&inputs),
        bounds,
        &early,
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
    Some(Input { start, size, name, early_owner: LibcMember::from_columns(columns) })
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

/// A name a script can spell as a literal pattern: no glob or quoting characters.
fn literal(name: &str) -> bool {
    literal_bytes(name, false)
}

fn literal_member(name: &str) -> bool {
    literal_bytes(name, true)
}

const HEADER: &str = "OVERWRITE_SECTIONS {
.text : { *(.text .text.*) }
.init : { *(.init) }
.fini : { *(.fini) }
.plt : { *(.plt) }
";

/// Phase-end markers delimiting Start, Run, Compile, Boot, and Realm in the code order.
const START_END: &str = "quench_pages_registered";
const RUN_END: &str = "quench_run_text_end";
const COMPILE_END: &str = "quench_compile_text_end";
const BOOT_END: &str = "quench_boot_text_end";

/// One Linux fault-around window (64 KiB): sections at or above this size trail smaller ranked
/// data so multi-megabyte blobs (such as 7.25 MiB `quench-stencils`) never split small constants.
const FAULT_AROUND_BYTES: u64 = 64 * 1024;
/// Distinct rank count below which small sections emit one clause per rank across objects.
const EXACT_RANK_LIMIT: usize = 24;
/// Maximum large (`>= FAULT_AROUND_BYTES`) sections emitted in individual trailing clauses.
const MAX_INDIVIDUAL_LARGE: usize = 8;
/// Deduplicated float/SIMD constant pools placed between small ranked `.rodata` and large blobs.
const MERGED_CONSTANTS: &str = "*(.rodata.cst4 .rodata.cst8 .rodata.cst16 .rodata.cst32)";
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
/// LLD respects rank order across object files), placing large blobs after small data and merged
/// `.rodata.cst*` pools, then the catch-all.
fn script(
    inputs: &[Input],
    ranks: &[Option<Rank>],
    unique: &HashSet<&str>,
    bounds: PhaseBounds,
    early: &str,
) -> String {
    let mut ranked: Vec<usize> = (0..inputs.len())
        .filter(|&index| {
            let name = inputs[index].name;
            ranks[index].is_some()
                && Region::of(name).is_some()
                && unique.contains(name)
                && literal(name)
        })
        .collect();
    ranked.sort_by_key(|&index| (ranks[index], inputs[index].start));
    let mut out = String::new();
    let mut overwrite = String::from(HEADER);
    if !early.is_empty() {
        writeln!(out, "SECTIONS {{ .quench.early : {{ {early} }} }} INSERT BEFORE .gcc_except_table;").expect("write to string");
        out.push_str("SECTIONS {\n");
    }
    for region in Region::ALL {
        let (small, large) = partition_region(inputs, &ranked, region);
        let small_buckets = bucket_small(inputs, ranks, &small, bounds);
        let large_buckets = bucket_large(inputs, &large);
        let target = if !early.is_empty() && region == Region::Constant {
            &mut out
        } else {
            &mut overwrite
        };
        push_region(target, region, &small_buckets, &large_buckets);
    }
    if early.is_empty() {
        overwrite.push_str("}\n");
        overwrite
    } else {
        out.push_str("} INSERT AFTER .eh_frame;\n");
        out.push_str(&overwrite);
        out.push_str("}\n");
        out
    }
}

fn partition_region(inputs: &[Input], ranked: &[usize], region: Region) -> (Vec<usize>, Vec<usize>) {
    let (mut small, mut large) = (Vec::new(), Vec::new());
    for &index in ranked {
        if Region::of(inputs[index].name) == Some(region) {
            if inputs[index].size < FAULT_AROUND_BYTES { small.push(index); }
            else { large.push(index); }
        }
    }
    (small, large)
}

fn distinct_ranks(ranks: &[Option<Rank>], indices: &[usize]) -> usize {
    let mut distinct = 0usize;
    let mut previous = None;
    for &index in indices {
        if previous != ranks[index] {
            distinct += 1;
            previous = ranks[index];
        }
    }
    distinct
}

fn bucket_small<'a>(
    inputs: &[Input<'a>],
    ranks: &[Option<Rank>],
    indices: &[usize],
    bounds: PhaseBounds,
) -> Vec<Vec<&'a str>> {
    if distinct_ranks(ranks, indices) <= EXACT_RANK_LIMIT {
        bucket_by_rank(inputs, ranks, indices)
    } else {
        bucket_by_phase(inputs, ranks, indices, bounds)
    }
}

fn bucket_by_rank<'a>(
    inputs: &[Input<'a>],
    ranks: &[Option<Rank>],
    indices: &[usize],
) -> Vec<Vec<&'a str>> {
    let mut buckets = Vec::new();
    let mut current = Vec::new();
    let mut previous = None;
    for &index in indices {
        if previous.is_some() && previous != ranks[index] {
            buckets.push(std::mem::take(&mut current));
        }
        previous = ranks[index];
        current.push(inputs[index].name);
    }
    if !current.is_empty() {
        buckets.push(current);
    }
    buckets
}

fn should_split_phase(prev: Option<Band>, band: Band, run_budget: usize, bytes: u64) -> (bool, bool) {
    let Some(prev_band) = prev else {
        return (false, false);
    };
    if prev_band != band {
        return (true, false);
    }
    let advance = band == Band::Run && RUN_BUCKET_BUDGETS.get(run_budget).is_some_and(|&cap| bytes >= cap);
    (advance, advance)
}

fn bucket_by_phase<'a>(
    inputs: &[Input<'a>],
    ranks: &[Option<Rank>],
    indices: &[usize],
    bounds: PhaseBounds,
) -> Vec<Vec<&'a str>> {
    let (mut buckets, mut current) = (Vec::new(), Vec::new());
    let (mut previous, mut run_budget, mut bytes) = (None, 0usize, 0u64);
    for &index in indices {
        let band = bounds.band(ranks[index].expect("ranked section").hot);
        let (split, advance) = should_split_phase(previous, band, run_budget, bytes);
        if split {
            buckets.push(std::mem::take(&mut current));
            bytes = 0;
            run_budget += usize::from(advance);
        }
        previous = Some(band);
        current.push(inputs[index].name);
        bytes += inputs[index].size;
    }
    if !current.is_empty() {
        buckets.push(current);
    }
    buckets
}

fn bucket_large<'a>(inputs: &[Input<'a>], indices: &[usize]) -> Vec<Vec<&'a str>> {
    if indices.is_empty() {
        return Vec::new();
    }
    if indices.len() <= MAX_INDIVIDUAL_LARGE {
        indices.iter().map(|&index| vec![inputs[index].name]).collect()
    } else {
        vec![indices.iter().map(|&index| inputs[index].name).collect()]
    }
}

fn push_clauses(out: &mut String, buckets: &[Vec<&str>]) {
    for names in buckets {
        if names.is_empty() {
            continue;
        }
        out.push_str("*(\n");
        for name in names {
            writeln!(out, "{name}").expect("write to string");
        }
        out.push_str(") ");
    }
}

fn push_region(
    out: &mut String,
    region: Region,
    small_buckets: &[Vec<&str>],
    large_buckets: &[Vec<&str>],
) {
    let section = region.section();
    write!(out, "{section} : {{ ").expect("write to string");
    push_clauses(out, small_buckets);
    if region == Region::Constant && !large_buckets.is_empty() {
        write!(out, "{MERGED_CONSTANTS} ").expect("write to string");
    }
    if region == Region::Constant {
        out.push_str("*(.quench.bootstrap_constants_end) ");
    }
    push_clauses(out, large_buckets);
    writeln!(out, "*({section} {section}.*) }}").expect("write to string");
}

#[cfg(test)]
#[path = "layout_projection_tests.rs"]
mod tests;
