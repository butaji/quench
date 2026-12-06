//! Derive a linker symbol order from executed code, so the functions a run
//! executes share pages instead of each faulting in its own neighbourhood.
//!
//! Inputs are cachegrind profiles (`--cache-sim=no --demangle=no`) of the
//! binary the order is for: symbol names carry the build's crate hashes, so
//! train and link the same profile. Names survive relinking, and cachegrind
//! keeps no call stack, which the lane's sibling-call chains would exhaust.
//! Functions are listed in first-appearance order across profiles, so a run
//! of the first profile's kind touches one contiguous region. (Ordering hot
//! functions first within a profile's group measured more resident pages.)
//! Layout changes, behavior does not.
//!
//! Profiles after `--run` describe a run phase instead: callgrind dumps split
//! at a start-of-run marker (`--dump-before`), whose final part holds only what
//! executes once start-up is over. Those functions come first, the first run
//! profile's in its order and the rest by how many run profiles executed them,
//! so the code every run touches is dense and start-up code stays apart.
//! Each further `--run` group is a later tier, ranked on its own after the
//! first and the dense family. `--dense PATTERN` places every function whose symbol contains PATTERN
//! (the interpreter's per-instruction lane handlers, `13dispatch_fast`): a run
//! reaches whichever handlers its code needs, so the whole family stays packed.
//! Profiles after `--sets` lead the order instead: every function they execute, by how many
//! of them execute it, then by exactly which (so code a few programs share sits together),
//! then first appearance. Profiled once with an empty compile cache and once warm, a corpus
//! then lays the code every run needs in one block and the compiler's and each feature's
//! code in blocks of their own (`tools/link-order.sh`; JS3 no-JIT peak text pages -15..-20%
//! against the first-touch order).
//! `--foreign-first` moves the code not generated from Rust ahead, keeping its order: in a
//! link that `llvm-bolt` rewrites, BOLT moves the Rust functions into its own hot text and
//! leaves that code in place (`bolt-profile`), packed instead of scattered through the gaps.

use std::{collections::HashSet, env, fs, process::Command, process::ExitCode};

/// The suffix thin LTO gives a promoted local symbol: a module hash, which
/// changes between builds while the function is the same.
const LTO_LOCAL_SUFFIX: &str = ".llvm.";

/// The exit status of a usage error.
const USAGE_ERROR_EXIT: u8 = 2;
/// The `--sets` group of profiles, and the `--run` group of a run tier (`main`'s grouping of
/// arguments; the start-up group is 0).
const SETS_GROUP: u8 = 1;
const RUN_GROUP: u8 = 2;

/// A symbol's name without its LTO module hash.
fn stable_name(name: &str) -> &str {
    name.split_once(LTO_LOCAL_SUFFIX)
        .map_or(name, |(stable, _)| stable)
}

/// The C runtime's entry and exit code: every run executes it, and valgrind
/// attributes it to no function, so it leads the order explicitly.
const PROCESS_RUNTIME: &[&str] = &[
    "_start",
    "deregister_tm_clones",
    "register_tm_clones",
    "__do_global_dtors_aux",
    "frame_dummy",
];

use quench_symbols::RUST_SYMBOL_PREFIX;

use quench_symbols::CODE_KINDS;

/// The binary's code symbols, by mangled name.
fn code_symbols(binary: &str) -> Result<Vec<String>, String> {
    let output = Command::new("nm")
        .args(["--defined-only", binary])
        .output()
        .map_err(|error| format!("nm: {error}"))?;
    let text = String::from_utf8(output.stdout).map_err(|error| error.to_string())?;
    Ok(text
        .lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            let (_, kind, name) = (fields.next()?, fields.next()?, fields.next()?);
            CODE_KINDS.contains(&kind).then(|| name.to_owned())
        })
        .collect())
}

/// The functions a profile executed, in first-appearance order. Callgrind
/// compresses a repeated name to its `(id)`, which the first use defines.
fn executed(profile: &str) -> Result<Vec<String>, String> {
    let text = fs::read_to_string(profile).map_err(|error| format!("{profile}: {error}"))?;
    let mut compressed = std::collections::HashMap::new();
    let mut seen = HashSet::new();
    let mut functions = Vec::new();
    for line in text.lines() {
        // A callee line (`cfn=`) may define a compressed name first.
        if let Some((id, defined)) = line
            .strip_prefix("cfn=(")
            .and_then(|rest| rest.split_once(')'))
            .filter(|(_, defined)| !defined.is_empty())
        {
            compressed.insert(id.to_owned(), defined.trim_start().to_owned());
            continue;
        }
        let Some(name) = line.strip_prefix("fn=") else {
            continue;
        };
        let name = match name.strip_prefix('(').and_then(|rest| rest.split_once(')')) {
            Some((id, "")) => compressed.get(id).cloned(),
            Some((id, defined)) => {
                let defined = defined.trim_start().to_owned();
                compressed.insert(id.to_owned(), defined.clone());
                Some(defined)
            }
            None => Some(name.to_owned()),
        };
        if let Some(name) = name.filter(|name| seen.insert(name.clone())) {
            functions.push(name);
        }
    }
    Ok(functions)
}

/// Functions by how many of `profiles` executed them, ties in first-appearance order.
fn ranked(profiles: &[String]) -> Result<Vec<String>, String> {
    let mut counts: std::collections::HashMap<String, (usize, usize)> =
        std::collections::HashMap::new();
    for profile in profiles {
        for name in executed(profile)? {
            let next = counts.len();
            counts
                .entry(stable_name(&name).to_owned())
                .or_insert((0, next))
                .0 += 1;
        }
    }
    let mut ranked: Vec<_> = counts.into_iter().collect();
    ranked.sort_by_key(|(_, (count, first_seen))| (std::cmp::Reverse(*count), *first_seen));
    Ok(ranked.into_iter().map(|(name, _)| name).collect())
}

/// Functions by how many of `profiles` executed them, then by which ones, then first appearance.
fn by_sets(profiles: &[String]) -> Result<Vec<String>, String> {
    let mut sets: std::collections::HashMap<String, (Vec<usize>, usize)> =
        std::collections::HashMap::new();
    for (index, profile) in profiles.iter().enumerate() {
        for name in executed(profile)? {
            let next = sets.len();
            let entry = sets
                .entry(stable_name(&name).to_owned())
                .or_insert((Vec::new(), next));
            if entry.0.last() != Some(&index) {
                entry.0.push(index);
            }
        }
    }
    let mut ordered: Vec<_> = sets.into_iter().collect();
    ordered.sort_by(|(_, (a, a_first)), (_, (b, b_first))| {
        b.len()
            .cmp(&a.len())
            .then_with(|| a.cmp(b))
            .then(a_first.cmp(b_first))
    });
    Ok(ordered.into_iter().map(|(name, _)| name).collect())
}

/// The first run tier's functions: its first profile's in order, then the others' ranked.
fn run_phase(profiles: &[String]) -> Result<Vec<String>, String> {
    let Some((first, rest)) = profiles.split_first() else {
        return Ok(Vec::new());
    };
    let mut order = executed(first)?;
    order.extend(ranked(rest)?);
    Ok(order)
}

/// Appends the binary's copies of `names` not yet ordered.
fn place<'a>(
    names: impl IntoIterator<Item = String>,
    known: &std::collections::HashMap<&'a str, Vec<&'a str>>,
    seen: &mut HashSet<&'a str>,
    order: &mut Vec<&'a str>,
) {
    for name in names {
        for name in known.get(stable_name(&name)).into_iter().flatten() {
            if seen.insert(*name) {
                order.push(name);
            }
        }
    }
}

/// The binary's copies of each stable name (`stable_name`): a profile may come from an earlier
/// link of the same build, so names are matched without LTO module hashes, and the binary's
/// current names are written. A name can belong to several local copies, which a profile cannot
/// tell apart; every copy is ordered.
fn known_names(symbols: &[String]) -> std::collections::HashMap<&str, Vec<&str>> {
    let mut known: std::collections::HashMap<&str, Vec<&str>> = std::collections::HashMap::new();
    for name in symbols {
        known.entry(stable_name(name)).or_default().push(name);
    }
    known
}

/// Places the process runtime, then the functions the `--sets` profiles execute.
fn place_sets<'a>(
    sets: &[String],
    known: &std::collections::HashMap<&'a str, Vec<&'a str>>,
    seen: &mut HashSet<&'a str>,
    order: &mut Vec<&'a str>,
) -> Result<(), String> {
    place(
        PROCESS_RUNTIME.iter().map(|name| (*name).to_owned()),
        known,
        seen,
        order,
    );
    place(by_sets(sets)?, known, seen, order);
    Ok(())
}

/// Places the run tiers in order: the first tier, the `--dense` family, then each later tier.
fn place_run_tiers<'a>(
    run: &[Vec<String>],
    dense: &[String],
    symbols: &[String],
    known: &std::collections::HashMap<&'a str, Vec<&'a str>>,
    seen: &mut HashSet<&'a str>,
    order: &mut Vec<&'a str>,
) -> Result<(), String> {
    let (first_tier, later_tiers) = run
        .split_first()
        .map_or((&[][..], &[][..]), |(first, later)| {
            (first.as_slice(), later)
        });
    place(run_phase(first_tier)?, known, seen, order);
    let dense_names = symbols
        .iter()
        .filter(|name| dense.iter().any(|pattern| name.contains(pattern.as_str())))
        .cloned();
    place(dense_names, known, seen, order);
    for tier in later_tiers {
        place(ranked(tier)?, known, seen, order);
    }
    Ok(())
}

/// Places the start-up profiles' functions, each profile after the process runtime.
fn place_startup<'a>(
    profiles: &[String],
    known: &std::collections::HashMap<&'a str, Vec<&'a str>>,
    seen: &mut HashSet<&'a str>,
    order: &mut Vec<&'a str>,
) -> Result<(), String> {
    for profile in profiles {
        place(
            PROCESS_RUNTIME
                .iter()
                .map(|name| (*name).to_owned())
                .chain(executed(profile)?),
            known,
            seen,
            order,
        );
    }
    Ok(())
}

fn run(
    binary: &str,
    out: &str,
    profiles: &[String],
    sets: &[String],
    run: &[Vec<String>],
    dense: &[String],
    foreign_first: bool,
) -> Result<(), String> {
    let symbols = code_symbols(binary)?;
    let known = known_names(&symbols);
    let mut seen = HashSet::new();
    let mut order: Vec<&str> = Vec::new();
    if !sets.is_empty() {
        place_sets(sets, &known, &mut seen, &mut order)?;
    }
    place_run_tiers(run, dense, &symbols, &known, &mut seen, &mut order)?;
    place_startup(profiles, &known, &mut seen, &mut order)?;
    if foreign_first {
        order.sort_by_key(|name| name.starts_with(RUST_SYMBOL_PREFIX));
    }
    write_order(out, &order)
}

/// Writes `order`, one symbol per line, to `out`.
fn write_order(out: &str, order: &[&str]) -> Result<(), String> {
    let mut text = order.join("\n");
    text.push('\n');
    fs::write(out, text).map_err(|error| format!("{out}: {error}"))?;
    eprintln!("{} symbols", order.len());
    Ok(())
}

/// Groups the profiles after the binary and the output by the flag that opens them: the start-up
/// profiles, the `--sets` profiles, and each `--run` tier's profiles.
fn group_profiles(rest: Vec<String>) -> (Vec<String>, Vec<String>, Vec<Vec<String>>) {
    let mut profiles = Vec::new();
    let mut sets = Vec::new();
    let mut run_profiles: Vec<Vec<String>> = Vec::new();
    let mut group: u8 = 0; // 0 start-up, SETS_GROUP, RUN_GROUP
    for argument in rest {
        match argument.as_str() {
            "--sets" => group = SETS_GROUP,
            "--run" => {
                group = RUN_GROUP;
                run_profiles.push(Vec::new());
            }
            _ => match group {
                0 => profiles.push(argument),
                SETS_GROUP => sets.push(argument),
                _ => run_profiles.last_mut().expect("a run tier").push(argument),
            },
        }
    }
    (profiles, sets, run_profiles)
}

/// Takes the `--foreign-first` flag and the `--dense` patterns out of the arguments; the rest
/// come back in order.
fn split_flags(arguments: &[String]) -> (Vec<String>, bool, Vec<String>) {
    let mut dense = Vec::new();
    let mut foreign_first = false;
    let mut rest = Vec::new();
    let mut arguments = arguments.iter();
    while let Some(argument) = arguments.next() {
        match (argument.as_str(), arguments.clone().next()) {
            ("--foreign-first", _) => foreign_first = true,
            ("--dense", Some(pattern)) => {
                dense.push(pattern.clone());
                arguments.next();
            }
            _ => rest.push(argument.clone()),
        }
    }
    (dense, foreign_first, rest)
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    let [binary, out, profiles @ ..] = args.as_slice() else {
        eprintln!(
            "usage: symbol-order <binary> <out.order> [--foreign-first] [--dense PATTERN]... <cachegrind.out>... [--sets <cachegrind.out>...] [--run <callgrind.out>...]..."
        );
        return ExitCode::from(USAGE_ERROR_EXIT);
    };
    let (dense, foreign_first, rest) = split_flags(profiles);
    // Each `--run` starts a run tier and `--sets` the leading set-ordered group; profiles
    // before either are start-up profiles.
    let (profiles, sets, run_profiles) = group_profiles(rest);
    match run(
        binary,
        out,
        &profiles,
        &sets,
        &run_profiles,
        &dense,
        foreign_first,
    ) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::from(1)
        }
    }
}
