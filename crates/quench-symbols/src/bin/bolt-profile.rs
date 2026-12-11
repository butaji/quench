//! Derive `llvm-bolt` inputs from executed instructions, so the basic blocks a run executes
//! share pages instead of sitting among the cold blocks of their functions.
//!
//! Inputs are callgrind profiles (`--dump-instr=yes --dump-line=no --demangle=no`) and the
//! binary they ran on, linked with `--emit-relocs`; its symbols place each address. Counts are
//! written per function offset, so they apply to a relink of the same build with another
//! symbol order, the binary BOLT rewrites. Every
//! executed instruction's count becomes a basic sample (BOLT's no-LBR profile), which gives
//! each block its execution count; BOLT moves the executed blocks of each function into hot
//! text, in `--order`'s function order, and the never-executed ones into cold text.
//!
//! Outputs, in the output directory:
//! - `profile.fdata`: the samples;
//! - `function.order`: `--order` (a `symbol-order` file) in BOLT's function names;
//! - `skip.funcs`: the functions BOLT leaves in place, all code not generated from Rust.
//!   glibc's single-thread atomics jump over a `lock` prefix, which BOLT splits off its
//!   instruction; the linked order keeps that code together instead (`symbol-order
//!   --foreign-first`).
//!
//! Profiles after `--late` lay out after the others: an instruction only they execute counts
//! once (`LATE_SAMPLE_COUNT`), the lowest density BOLT orders, and an instruction the others
//! execute keeps their count. Their code joins hot text behind the code the other profiles
//! run (`-reorder-functions=cdsort` sorts by density), so a workload that trains a separate
//! path (the Wasm load path) leaves the other workloads' hot pages as they were.
//!
//! `--dense PATTERN` counts every instruction of the functions whose symbol contains
//! PATTERN as executed, so they stay whole in hot text: the interpreter's dispatch
//! (`run_frame_general_until`, the lane handlers `13dispatch_fast`) reaches whichever
//! blocks a program's code needs, which short training programs rarely cover.

use std::{
    collections::{BTreeMap, HashMap},
    env, fs,
    io::{BufRead, BufReader, Write},
    process::{Command, ExitCode, Stdio},
};

use quench_symbols::RUST_SYMBOL_PREFIX;

use quench_symbols::CODE_KINDS;

/// The `nm` kind of local code, whose BOLT name carries a disambiguating count.
const LOCAL_CODE_KIND: &str = "t";

/// The header of a basic-sample (no-LBR) BOLT profile.
const NO_LBR_HEADER: &str = "no_lbr";

/// The count of an instruction only `--late` profiles execute: the least BOLT reads as executed.
const LATE_SAMPLE_COUNT: u64 = 1;

/// The radix of the hexadecimal addresses `nm` and `objdump` print.
const HEX_RADIX: u32 = 16;

/// The exit status of a usage error.
const USAGE_EXIT_STATUS: u8 = 2;

/// A code symbol of the binary.
struct Symbol {
    address: u64,
    size: u64,
    /// The mangled name, as `symbol-order` writes it.
    name: String,
    /// BOLT's name: a local function is `name/k`, the k-th local symbol of that name in
    /// symbol-table order.
    bolt_name: String,
}

/// The binary's code symbols in symbol-table order (`nm -p`), with BOLT's names.
fn code_symbols(binary: &str) -> Result<Vec<Symbol>, String> {
    let output = Command::new("nm")
        .args(["-p", "-S", "--defined-only", binary])
        .output()
        .map_err(|error| format!("nm: {error}"))?;
    let text = String::from_utf8(output.stdout).map_err(|error| error.to_string())?;
    let mut locals: HashMap<String, usize> = HashMap::new();
    let mut symbols = Vec::new();
    for line in text.lines() {
        let fields: Vec<&str> = line.split_whitespace().collect();
        let [address, size, kind, name] = fields[..] else {
            continue;
        };
        if !CODE_KINDS.contains(&kind) {
            continue;
        }
        let bolt_name = if kind == LOCAL_CODE_KIND {
            let count = locals.entry(name.to_owned()).or_default();
            *count += 1;
            format!("{name}/{count}")
        } else {
            name.to_owned()
        };
        let (Ok(address), Ok(size)) = (
            u64::from_str_radix(address, HEX_RADIX),
            u64::from_str_radix(size, HEX_RADIX),
        ) else {
            continue;
        };
        symbols.push(Symbol {
            address,
            size,
            name: name.to_owned(),
            bolt_name,
        });
    }
    Ok(symbols)
}

/// Adds each executed instruction's count from a callgrind profile. A position is absolute
/// (`0x...`), relative to the previous one (`+n`, `-n`) or the same (`*`); the cost line after
/// `calls=` is a call's inclusive cost, not its instruction's.
fn add_counts(profile: &str, counts: &mut HashMap<u64, u64>) -> Result<(), String> {
    let file = fs::File::open(profile).map_err(|error| format!("{profile}: {error}"))?;
    let mut address = 0u64;
    let mut call_cost = false;
    for line in BufReader::new(file).lines() {
        let line = line.map_err(|error| format!("{profile}: {error}"))?;
        if line.starts_with("calls=") {
            call_cost = true;
            continue;
        }
        let mut fields = line.split_whitespace();
        let Some(position) = fields.next() else {
            continue;
        };
        address = if let Some(hex) = position.strip_prefix("0x") {
            u64::from_str_radix(hex, HEX_RADIX).map_err(|error| format!("{profile}: {error}"))?
        } else if let Some(delta) = position.strip_prefix('+') {
            address + delta.parse::<u64>().map_err(|error| error.to_string())?
        } else if let Some(delta) = position.strip_prefix('-') {
            address - delta.parse::<u64>().map_err(|error| error.to_string())?
        } else if position == "*" {
            address
        } else {
            continue;
        };
        if std::mem::take(&mut call_cost) {
            continue;
        }
        if let Some(count) = fields.next().and_then(|count| count.parse::<u64>().ok()) {
            *counts.entry(address).or_default() += count;
        }
    }
    Ok(())
}

/// A callgrind position: absolute (`0x...`), relative to `address` (`+n`, `-n`) or the same
/// (`*`); `None` for anything else.
fn position(spec: &str, address: u64) -> Option<u64> {
    if let Some(hex) = spec.strip_prefix("0x") {
        u64::from_str_radix(hex, HEX_RADIX).ok()
    } else if let Some(delta) = spec.strip_prefix('+') {
        Some(address + delta.parse::<u64>().ok()?)
    } else if let Some(delta) = spec.strip_prefix('-') {
        address.checked_sub(delta.parse::<u64>().ok()?)
    } else {
        (spec == "*").then_some(address)
    }
}

/// Adds the taken branches and calls of a callgrind profile recorded with
/// `--collect-jumps=yes`, by source and target address. A `jump=`, `jcnd=` or `calls=` line
/// names the count and the target; the position line after it is the source instruction. A
/// conditional jump's count is `taken/executed`.
fn add_branches(profile: &str, branches: &mut HashMap<(u64, u64), u64>) -> Result<(), String> {
    let file = fs::File::open(profile).map_err(|error| format!("{profile}: {error}"))?;
    let mut address = 0u64;
    let mut pending: Option<(u64, u64)> = None;
    for line in BufReader::new(file).lines() {
        let line = line.map_err(|error| format!("{profile}: {error}"))?;
        let edge = ["jump=", "jcnd=", "calls="]
            .iter()
            .find_map(|kind| line.strip_prefix(kind));
        if let Some(rest) = edge {
            let mut fields = rest.split_whitespace();
            let count = fields
                .next()
                .and_then(|count| count.split('/').next()?.parse::<u64>().ok());
            let target = fields.next().and_then(|target| position(target, address));
            pending = count.zip(target);
            continue;
        }
        let Some(source) = line
            .split_whitespace()
            .next()
            .and_then(|spec| position(spec, address))
        else {
            continue;
        };
        address = source;
        if let Some((count, target)) = pending.take().filter(|&(count, _)| count > 0) {
            *branches.entry((source, target)).or_default() += count;
        }
    }
    Ok(())
}

/// Calls `visit` with every instruction address `objdump` disassembles in the binary.
fn instructions(binary: &str, mut visit: impl FnMut(u64)) -> Result<(), String> {
    let mut child = Command::new("objdump")
        .args(["-d", "--no-show-raw-insn", binary])
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|error| format!("objdump: {error}"))?;
    let stdout = child.stdout.take().ok_or("objdump: no output")?;
    for line in BufReader::new(stdout).lines() {
        let line = line.map_err(|error| format!("objdump: {error}"))?;
        let address = line.trim_start().split_once(":\t");
        if let Some(Ok(address)) =
            address.map(|(address, _)| u64::from_str_radix(address, HEX_RADIX))
        {
            visit(address);
        }
    }
    child.wait().map_err(|error| format!("objdump: {error}"))?;
    Ok(())
}

/// Where each address lies: the symbol that contains it. Aliases share an address; BOLT knows
/// the function by any of its names, so the first symbol of an address is the one located.
struct Locator<'a> {
    symbols: &'a [Symbol],
    by_address: BTreeMap<u64, usize>,
}

impl<'a> Locator<'a> {
    fn new(symbols: &'a [Symbol]) -> Self {
        let mut by_address = BTreeMap::new();
        for (index, symbol) in symbols.iter().enumerate() {
            if symbol.size > 0 {
                by_address.entry(symbol.address).or_insert(index);
            }
        }
        Self {
            symbols,
            by_address,
        }
    }

    /// The index of the symbol containing `address`, if one does.
    fn containing(&self, address: u64) -> Option<usize> {
        let (_, &index) = self.by_address.range(..=address).next_back()?;
        let symbol = &self.symbols[index];
        (address < symbol.address + symbol.size).then_some(index)
    }
}

/// The executed counts of `profiles`, with the `late` profiles' instructions that no other
/// profile executes counted once (`LATE_SAMPLE_COUNT`).
fn counts_of(profiles: &[String], late: &[String]) -> Result<HashMap<u64, u64>, String> {
    let mut counts = HashMap::new();
    for profile in profiles {
        add_counts(profile, &mut counts)?;
    }
    let mut late_counts = HashMap::new();
    for profile in late {
        add_counts(profile, &mut late_counts)?;
    }
    for address in late_counts.into_keys() {
        counts.entry(address).or_insert(LATE_SAMPLE_COUNT);
    }
    Ok(counts)
}

/// The executed counts of the addresses inside a symbol, by (symbol, offset).
fn samples_of(counts: &HashMap<u64, u64>, locator: &Locator) -> BTreeMap<(usize, u64), u64> {
    let mut samples = BTreeMap::new();
    for (&address, &count) in counts {
        if let Some(index) = locator.containing(address) {
            *samples
                .entry((index, address - locator.symbols[index].address))
                .or_default() += count;
        }
    }
    samples
}

/// One bit per symbol, set when its name contains one of the `dense` patterns.
fn dense_symbol_bits(symbols: &[Symbol], dense: &[String]) -> Vec<u64> {
    symbols
        .chunks(u64::BITS as usize)
        .map(|chunk| {
            chunk.iter().enumerate().fold(0, |word, (bit, symbol)| {
                let is_dense = dense
                    .iter()
                    .any(|pattern| symbol.name.contains(pattern.as_str()));
                word | (u64::from(is_dense) << bit)
            })
        })
        .collect()
}

/// Counts every instruction of the `dense` functions as executed once, so they stay whole in hot
/// text.
fn add_dense(
    binary: &str,
    symbols: &[Symbol],
    dense: &[String],
    locator: &Locator,
    samples: &mut BTreeMap<(usize, u64), u64>,
) -> Result<(), String> {
    let dense_bits = dense_symbol_bits(symbols, dense);
    let is_dense = |index: usize| {
        let word = dense_bits[index / u64::BITS as usize];
        (word >> (index % u64::BITS as usize)) & 1 != 0
    };
    instructions(binary, |address| {
        if let Some(index) = locator.containing(address).filter(|&index| is_dense(index)) {
            samples
                .entry((index, address - symbols[index].address))
                .or_insert(1);
        }
    })
}

/// The BOLT profile of the taken branches and calls (`--branches`): one line per located edge.
fn branch_fdata(
    profiles: &[String],
    symbols: &[Symbol],
    locator: &Locator,
) -> Result<Vec<u8>, String> {
    let mut edges = HashMap::new();
    for profile in profiles {
        add_branches(profile, &mut edges)?;
    }
    let mut located: BTreeMap<((usize, u64), (usize, u64)), u64> = BTreeMap::new();
    for (&(source, target), &count) in &edges {
        if let (Some(from), Some(to)) = (locator.containing(source), locator.containing(target)) {
            *located
                .entry((
                    (from, source - symbols[from].address),
                    (to, target - symbols[to].address),
                ))
                .or_default() += count;
        }
    }
    let mut fdata = Vec::new();
    for (((from, from_offset), (to, to_offset)), count) in &located {
        writeln!(
            fdata,
            "1 {} {from_offset:x} 1 {} {to_offset:x} 0 {count}",
            symbols[*from].bolt_name, symbols[*to].bolt_name
        )
        .map_err(|error| error.to_string())?;
    }
    eprintln!("{} branches", located.len());
    Ok(fdata)
}

/// The BOLT profile of the basic samples: a `no_lbr` header, then one line per executed offset.
fn sample_fdata(
    samples: &BTreeMap<(usize, u64), u64>,
    symbols: &[Symbol],
) -> Result<Vec<u8>, String> {
    let mut fdata = Vec::new();
    writeln!(fdata, "{NO_LBR_HEADER}").map_err(|error| error.to_string())?;
    for (&(index, offset), count) in samples {
        writeln!(fdata, "1 {} {offset:x} {count}", symbols[index].bolt_name)
            .map_err(|error| error.to_string())?;
    }
    Ok(fdata)
}

/// `skip.funcs`: the functions BOLT leaves in place, every symbol not generated from Rust.
fn write_skip(out: &str, symbols: &[Symbol]) -> Result<(), String> {
    let skip: Vec<&str> = symbols
        .iter()
        .filter(|symbol| !symbol.name.starts_with(RUST_SYMBOL_PREFIX))
        .map(|symbol| symbol.bolt_name.as_str())
        .collect();
    fs::write(format!("{out}/skip.funcs"), skip.join("\n") + "\n")
        .map_err(|error| error.to_string())
}

/// `function.order`: the names in `order`, each as the BOLT names of its symbols.
fn write_order(out: &str, order: &str, symbols: &[Symbol]) -> Result<(), String> {
    let text = fs::read_to_string(order).map_err(|error| format!("{order}: {error}"))?;
    let mut names: HashMap<&str, Vec<&str>> = HashMap::new();
    for symbol in symbols {
        names
            .entry(symbol.name.as_str())
            .or_default()
            .push(symbol.bolt_name.as_str());
    }
    let ordered: Vec<&str> = text
        .lines()
        .flat_map(|name| names.get(name.trim()).into_iter().flatten().copied())
        .collect();
    fs::write(format!("{out}/function.order"), ordered.join("\n") + "\n")
        .map_err(|error| error.to_string())
}

fn run(
    binary: &str,
    out: &str,
    order: Option<&str>,
    dense: &[String],
    branches: bool,
    profiles: &[String],
    late: &[String],
) -> Result<(), String> {
    let symbols = code_symbols(binary)?;
    let counts = counts_of(profiles, late)?;
    let locator = Locator::new(&symbols);
    let mut samples = samples_of(&counts, &locator);
    if !dense.is_empty() {
        add_dense(binary, &symbols, dense, &locator, &mut samples)?;
    }
    fs::create_dir_all(out).map_err(|error| format!("{out}: {error}"))?;
    let fdata = if branches {
        branch_fdata(profiles, &symbols, &locator)?
    } else {
        sample_fdata(&samples, &symbols)?
    };
    fs::write(format!("{out}/profile.fdata"), fdata).map_err(|error| error.to_string())?;
    write_skip(out, &symbols)?;
    if let Some(order) = order {
        write_order(out, order, &symbols)?;
    }
    eprintln!("{} samples", samples.len());
    Ok(())
}

/// The options and profile groups of a command line, after the binary and the output directory.
#[derive(Default)]
struct Invocation {
    order: Option<String>,
    branches: bool,
    dense: Vec<String>,
    profiles: Vec<String>,
    late: Vec<String>,
}

/// Reads the options and the profiles that follow the binary and the output directory.
fn parse_invocation(rest: &[String]) -> Invocation {
    let mut invocation = Invocation::default();
    let mut in_late = false;
    let mut arguments = rest.iter();
    while let Some(argument) = arguments.next() {
        match argument.as_str() {
            "--order" => invocation.order = arguments.next().cloned(),
            "--dense" => invocation.dense.extend(arguments.next().cloned()),
            "--branches" => invocation.branches = true,
            "--late" => in_late = true,
            _ if in_late => invocation.late.push(argument.clone()),
            _ => invocation.profiles.push(argument.clone()),
        }
    }
    invocation
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    let [binary, out, rest @ ..] = args.as_slice() else {
        eprintln!(
            "usage: bolt-profile <binary> <out-dir> [--order FILE] [--dense PATTERN]... <callgrind.out>... [--late <callgrind.out>...]"
        );
        return ExitCode::from(USAGE_EXIT_STATUS);
    };
    let invocation = parse_invocation(rest);
    if invocation.branches && !invocation.late.is_empty() {
        eprintln!("--late takes basic samples; it does not combine with --branches");
        return ExitCode::from(USAGE_EXIT_STATUS);
    }
    match run(
        binary,
        out,
        invocation.order.as_deref(),
        &invocation.dense,
        invocation.branches,
        &invocation.profiles,
        &invocation.late,
    ) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::from(1)
        }
    }
}
