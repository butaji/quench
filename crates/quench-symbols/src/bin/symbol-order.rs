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
//! Each `--sets` group leads the groups that follow it. Within each, order functions by
//! how many profiles use them, then exactly which ones, then first appearance. A function
//! shared across groups lives with its earliest users. This keeps the entry paths together
//! even when many more profiles exercise the rest of the runtime.
//! `--foreign-first` moves the code not generated from Rust ahead, keeping its order: in a
//! link that `llvm-bolt` rewrites, BOLT moves the Rust functions into its own hot text and
//! leaves that code in place (`bolt-profile`), packed instead of scattered through the gaps.

use std::{collections::HashSet, env, fs, process::Command, process::ExitCode};

/// The suffix thin LTO gives a promoted local symbol: a module hash, which
/// changes between builds while the function is the same.
const LTO_LOCAL_SUFFIX: &str = ".llvm.";

/// The exit status of a usage error.
const USAGE_ERROR_EXIT: u8 = 2;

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
    if !output.status.success() {
        return Err(format!(
            "nm {binary}: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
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

/// A stable name owns every copy the linker must place, until the earliest
/// profile group that needs it takes them all. LTO can give each copy a new hash.
#[derive(Default)]
struct Layout<'a> {
    pending: std::collections::HashMap<&'a str, Vec<&'a str>>,
    order: Vec<&'a str>,
}

impl<'a> Layout<'a> {
    fn new(symbols: &'a [String]) -> Self {
        let mut layout = Self::default();
        for name in symbols {
            let copies = layout.pending.entry(stable_name(name)).or_default();
            if !copies.contains(&name.as_str()) {
                copies.push(name);
            }
        }
        layout
    }

    fn place(&mut self, names: impl IntoIterator<Item = impl AsRef<str>>) {
        for name in names {
            if let Some(copies) = self.pending.remove(stable_name(name.as_ref())) {
                self.order.extend(copies);
            }
        }
    }

    fn place_sets(&mut self, sets: &[Vec<String>]) -> Result<(), String> {
        if !sets.is_empty() {
            self.place(PROCESS_RUNTIME);
        }
        for group in sets {
            if group.is_empty() {
                return Err("--sets requires at least one profile".into());
            }
            self.place(by_sets(group)?);
        }
        Ok(())
    }

    /// The first run tier, the dense family, then each later tier.
    fn place_run_tiers(
        &mut self,
        run: &[Vec<String>],
        dense: &[String],
        symbols: &[String],
    ) -> Result<(), String> {
        let (first, rest) = run
            .split_first()
            .map_or((&[][..], &[][..]), |(first, rest)| (first.as_slice(), rest));
        self.place(run_phase(first)?);
        self.place(
            symbols
                .iter()
                .filter(|name| dense.iter().any(|pattern| name.contains(pattern.as_str()))),
        );
        for tier in rest {
            self.place(ranked(tier)?);
        }
        Ok(())
    }
}

fn run(
    binary: &str,
    out: &str,
    profiles: &Profiles,
    dense: &[String],
    foreign_first: bool,
) -> Result<(), String> {
    let symbols = code_symbols(binary)?;
    let mut layout = Layout::new(&symbols);
    layout.place_sets(&profiles.sets)?;
    layout.place_run_tiers(&profiles.run, dense, &symbols)?;
    if !profiles.startup.is_empty() {
        layout.place(PROCESS_RUNTIME);
    }
    for profile in &profiles.startup {
        layout.place(executed(profile)?);
    }
    if foreign_first {
        layout
            .order
            .sort_by_key(|name| name.starts_with(RUST_SYMBOL_PREFIX));
    }
    write_order(out, &layout.order)
}

/// Writes `order`, one symbol per line, to `out`.
fn write_order(out: &str, order: &[&str]) -> Result<(), String> {
    let mut text = order.join("\n");
    text.push('\n');
    fs::write(out, text).map_err(|error| format!("{out}: {error}"))?;
    eprintln!("{} symbols", order.len());
    Ok(())
}

#[derive(Default)]
struct Profiles {
    startup: Vec<String>,
    sets: Vec<Vec<String>>,
    run: Vec<Vec<String>>,
}

fn group_profiles(rest: Vec<String>) -> Profiles {
    let mut profiles = Profiles::default();
    let mut group = &mut profiles.startup;
    for argument in rest {
        match argument.as_str() {
            "--sets" => group = profiles.sets.push_mut(Vec::new()),
            "--run" => group = profiles.run.push_mut(Vec::new()),
            _ => group.push(argument),
        }
    }
    profiles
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
            "usage: symbol-order <binary> <out.order> [--foreign-first] [--dense PATTERN]... <cachegrind.out>... [--sets <cachegrind.out>...]... [--run <callgrind.out>...]..."
        );
        return ExitCode::from(USAGE_ERROR_EXIT);
    };
    let (dense, foreign_first, rest) = split_flags(profiles);
    match run(binary, out, &group_profiles(rest), &dense, foreign_first) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::from(1)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeated_sets_and_run_tiers_keep_their_boundaries() {
        let args = [
            "start", "--sets", "a", "b", "--sets", "c", "--run", "d", "--run", "e",
        ];
        let groups = group_profiles(args.map(String::from).into());
        assert_eq!(groups.startup, ["start"]);
        assert_eq!(groups.sets, [vec!["a", "b"], vec!["c"]]);
        assert_eq!(groups.run, [vec!["d"], vec!["e"]]);
    }

    #[test]
    fn first_use_places_all_local_copies_once() {
        let symbols = [
            "later",
            "shared.llvm.42",
            "first",
            "shared.llvm.67",
            "first",
        ]
        .map(String::from);
        let mut layout = Layout::new(&symbols);
        layout.place(["first", "shared.llvm.12"]);
        layout.place(["later", "first", "shared"]);
        assert_eq!(
            layout.order,
            ["first", "shared.llvm.42", "shared.llvm.67", "later"]
        );
    }
}
