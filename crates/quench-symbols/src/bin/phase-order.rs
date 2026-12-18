//! Partition a trained link order by each function's residency lifetime: the last run phase that
//! executes it. A process first starts: until `quench_pages_registered` every page it touches
//! faults in with its 64 KiB neighbourhood, so the code that runs then (the start block) leads
//! the order, one window wide. Then it passes four phases, each ended by a marker function the runtime's phase
//! end calls (`quench_runtime::host::phase_end`): the realm's build (ends at `quench_realm_built`),
//! the host's start (`quench_boot_done`), the entry's compilation (`quench_entry_compiled`) and
//! the run. The order becomes
//!
//! ```text
//! start | run | quench_run_text_end | compile | quench_compile_text_end | boot | quench_boot_text_end | realm
//! ```
//!
//! so each phase's end releases the code whose lifetime ended with it (`resident_pages`). A
//! lifetime is the earliest phase end any training program stops using the function at
//! (`placements`): a program that runs it later refaults its page once. Within a region the code
//! of the smallest programs comes first (`partition`), then the trained order. A function no
//! profile executed keeps the run region.
//!
//! Inputs are callgrind profiles split with `--dump-before=quench_pages_registered
//! --dump-before=quench_realm_built
//! --dump-before=quench_boot_done --dump-before=quench_entry_compiled --demangle=no`: `BASE.1`,
//! `BASE.2`, ... hold the parts a marker ended (its name on the part's `desc: Trigger:` line),
//! `BASE` the final part.
//!
//! usage: phase-order <order-in> <order-out> <callgrind-base>...

use std::{
    collections::{HashMap, HashSet},
    env, fs,
    process::ExitCode,
};

use quench_symbols::{USAGE_EXIT, write_lines};

/// A residency lifetime: the last phase that executes a function.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Phase {
    Start,
    Realm,
    Boot,
    Compile,
    Run,
}

impl Phase {
    /// The phase a profile part belongs to, from the marker that ended it (none: the final part).
    fn ended_by(trigger: Option<&str>) -> Self {
        match trigger {
            Some(trigger) if trigger.contains(PAGES_REGISTERED) => Self::Start,
            Some(trigger) if trigger.contains(REALM_BUILT) => Self::Realm,
            Some(trigger) if trigger.contains(BOOT_DONE) => Self::Boot,
            Some(trigger) if trigger.contains(ENTRY_COMPILED) => Self::Compile,
            _ => Self::Run,
        }
    }
}

/// The header line naming what ended a callgrind part.
const TRIGGER: &str = "desc: Trigger:";
/// The marker that ends the process start: faults map one page from there on.
const PAGES_REGISTERED: &str = "quench_pages_registered";
/// The marker that ends the realm's build.
const REALM_BUILT: &str = "quench_realm_built";
/// The marker that ends boot.
const BOOT_DONE: &str = "quench_boot_done";
/// The marker that ends the entry's compilation.
const ENTRY_COMPILED: &str = "quench_entry_compiled";
/// The function the order places after the run region.
const RUN_TEXT_END: &str = "quench_run_text_end";
/// The function the order places after the compile region.
const COMPILE_TEXT_END: &str = "quench_compile_text_end";
/// The function the order places after the boot region.
const BOOT_TEXT_END: &str = "quench_boot_text_end";
/// Phase-end and trigger markers placed explicitly rather than bucketed by callgrind hits.
const PHASE_MARKERS: [&str; 7] = [
    RUN_TEXT_END,
    COMPILE_TEXT_END,
    BOOT_TEXT_END,
    PAGES_REGISTERED,
    ENTRY_COMPILED,
    BOOT_DONE,
    REALM_BUILT,
];

/// A symbol's name as trained orders write it: crate hashes as `Cs_`, no LTO module hash.
fn stable(name: &str) -> String {
    let name = name.split_once(".llvm.").map_or(name, |(stable, _)| stable);
    let mut out = String::with_capacity(name.len());
    let mut rest = name;
    while let Some(at) = rest.find("Cs") {
        out.push_str(&rest[..at + 2]);
        let tail = &rest[at + 2..];
        let hash = tail
            .find(|c: char| !c.is_ascii_alphanumeric())
            .unwrap_or(tail.len());
        if hash > 0 && tail[hash..].starts_with('_') {
            rest = &tail[hash..];
        } else {
            rest = tail;
        }
    }
    out.push_str(rest);
    out
}

/// The functions one callgrind part executed and the marker that ended it.
fn part(path: &str) -> Result<(Option<String>, Vec<String>), String> {
    let text = fs::read_to_string(path).map_err(|error| format!("{path}: {error}"))?;
    let mut trigger = None;
    let mut compressed = HashMap::new();
    let mut functions = Vec::new();
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix(TRIGGER) {
            trigger = Some(rest.trim().to_owned());
            continue;
        }
        let Some(name) = line
            .strip_prefix("fn=")
            .or_else(|| line.strip_prefix("cfn="))
        else {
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
        // A callee line names a function another part may run; only `fn=` executed here.
        if line.starts_with("fn=")
            && let Some(name) = name
        {
            functions.push(stable(&name));
        }
    }
    Ok((
        trigger.filter(|trigger| !trigger.contains("termination")),
        functions,
    ))
}

/// The parts of the profile `base`, in time order: `base.1`, `base.2`, ..., then `base`.
fn parts(base: &str) -> Vec<String> {
    let mut parts: Vec<String> = (1..)
        .map(|index| format!("{base}.{index}"))
        .take_while(|path| fs::metadata(path).is_ok())
        .collect();
    parts.push(base.to_owned());
    parts
}

/// Where one function goes: its lifetime and how many training programs execute it.
#[derive(Clone, PartialEq, Eq, Debug)]
struct Placement {
    lifetime: Phase,
    /// Whether a program executes it before its pages fault one at a time.
    starts: bool,
    /// The profile parts that execute it, as ranks: the smallest program's parts first, each
    /// program's parts in time order. Sorted ascending.
    parts: Vec<u32>,
}

/// Each function's placement. Its lifetime is the earliest phase a training program ends its use
/// in: every program passes that phase end, and a program that runs the function later refaults
/// its page once, after the release, and keeps it from then on.
fn placements(bases: &[String]) -> Result<HashMap<String, Placement>, String> {
    let mut lifetimes: HashMap<String, Phase> = HashMap::new();
    let mut starts: HashSet<String> = HashSet::new();
    // Each program's parts in time order, with the program's size: the functions it executes.
    let mut programs: Vec<(usize, Vec<Vec<String>>)> = Vec::new();
    for base in bases {
        let mut latest: HashMap<String, Phase> = HashMap::new();
        let mut runs = Vec::new();
        for path in parts(base) {
            let (trigger, functions) = part(&path)?;
            let phase = Phase::ended_by(trigger.as_deref());
            if phase == Phase::Start {
                starts.extend(functions.iter().cloned());
            }
            for name in &functions {
                let entry = latest.entry(name.clone()).or_insert(phase);
                *entry = (*entry).max(phase);
            }
            runs.push(functions);
        }
        programs.push((latest.len(), runs));
        for (name, phase) in latest {
            let entry = lifetimes.entry(name).or_insert(phase);
            *entry = (*entry).min(phase);
        }
    }
    // Rank the parts: smallest program first, each program's parts in time order.
    programs.sort_by_key(|(size, _)| *size);
    let mut placements: HashMap<String, Placement> = lifetimes
        .into_iter()
        .map(|(name, lifetime)| {
            let starts = starts.contains(&name);
            (
                name,
                Placement {
                    lifetime,
                    starts,
                    parts: Vec::new(),
                },
            )
        })
        .collect();
    let ranked = programs.iter().flat_map(|(_, runs)| runs);
    for (rank, run) in ranked.enumerate() {
        for name in run {
            if let Some(placement) = placements.get_mut(name)
                && placement.parts.last() != Some(&(rank as u32))
            {
                placement.parts.push(rank as u32);
            }
        }
    }
    Ok(placements)
}

/// `order` partitioned by lifetime, latest first, with the region markers between, after the start
/// block: the functions that run before pages fault one at a time, in trained order, whatever
/// their lifetime (they stay resident: the start block is one window), then those the trained
/// order lacks. Within a
/// region, functions sort by the profile parts that run them, the smallest program's first: the
/// code the smallest program runs in each phase is one dense block, then what the next smallest
/// adds, so each program's code spans few pages. Functions run by the same parts keep the trained order.
fn prior_lifetimes<'a>(order: &[&'a str]) -> HashMap<&'a str, Phase> {
    let mut prior = HashMap::new();
    let mut phase = Phase::Run;
    for &name in order {
        match name {
            RUN_TEXT_END => phase = Phase::Compile,
            COMPILE_TEXT_END => phase = Phase::Boot,
            BOOT_TEXT_END => phase = Phase::Realm,
            _ if PHASE_MARKERS.contains(&name) => {}
            _ => {
                prior.entry(name).or_insert(phase);
            }
        }
    }
    prior
}

fn unlisted_starts<'a>(
    order: &[&'a str],
    placements: &'a HashMap<String, Placement>,
) -> Vec<&'a str> {
    // A start function the trained order lacks would land wherever the linker puts unordered code.
    let listed: HashSet<&str> = order.iter().copied().collect();
    let mut unlisted: Vec<&'a str> = placements
        .iter()
        // Only Rust symbols: the loader's and the C library's code is not this binary's to place.
        .filter(|(name, placement)| {
            placement.starts && name.starts_with("_R") && !listed.contains(name.as_str())
        })
        .map(|(name, _)| name.as_str())
        .collect();
    unlisted.sort_unstable();
    unlisted
}

fn region_bucket<'a>(
    order: &[&'a str],
    placements: &'a HashMap<String, Placement>,
    prior: &HashMap<&'a str, Phase>,
    wanted: Phase,
) -> Vec<&'a str> {
    let mut names: Vec<&'a str> = order
        .iter()
        .copied()
        .filter(|name| {
            let entry = placements.get(*name);
            let lifetime = entry.map_or_else(
                || prior.get(name).copied().unwrap_or(Phase::Run),
                |it| it.lifetime,
            );
            !PHASE_MARKERS.contains(name)
                && !entry.is_some_and(|it| it.starts)
                && lifetime == wanted
        })
        .collect();
    // A function no part runs (empty) sorts last.
    names.sort_by(|a, b| {
        let parts = |name: &str| placements.get(name).map_or(&[][..], |it| it.parts.as_slice());
        let (a, b) = (parts(a), parts(b));
        a.is_empty().cmp(&b.is_empty()).then_with(|| a.cmp(b))
    });
    names
}

fn partition<'a>(order: &[&'a str], placements: &'a HashMap<String, Placement>) -> Vec<&'a str> {
    let prior = prior_lifetimes(order);
    let mut out: Vec<&str> = Vec::with_capacity(order.len() + PHASE_MARKERS.len());
    out.extend(order.iter().copied().filter(|name| {
        !PHASE_MARKERS.contains(name) && placements.get(*name).is_some_and(|it| it.starts)
    }));
    out.extend(unlisted_starts(order, placements));
    out.push(PAGES_REGISTERED);
    for (phase, boundary, trigger) in [
        (Phase::Run, RUN_TEXT_END, ENTRY_COMPILED),
        (Phase::Compile, COMPILE_TEXT_END, BOOT_DONE),
        (Phase::Boot, BOOT_TEXT_END, REALM_BUILT),
    ] {
        out.extend(region_bucket(order, placements, &prior, phase));
        out.push(boundary);
        out.push(trigger);
    }
    out.extend(region_bucket(order, placements, &prior, Phase::Realm));
    out
}

fn run(input: &str, output: &str, bases: &[String]) -> Result<(), String> {
    let text = fs::read_to_string(input).map_err(|error| format!("{input}: {error}"))?;
    let order: Vec<&str> = text.lines().filter(|line| !line.is_empty()).collect();
    let placements = placements(bases)?;
    let out = partition(&order, &placements);
    let count = |wanted| {
        order
            .iter()
            .filter(|name| {
                placements
                    .get(**name)
                    .is_some_and(|it| it.lifetime == wanted)
            })
            .count()
    };
    let started = order
        .iter()
        .filter(|name| placements.get(**name).is_some_and(|it| it.starts))
        .count();
    eprintln!(
        "{} symbols: start {started}, realm {}, boot {}, compile {}, run {}",
        out.len(),
        count(Phase::Realm),
        count(Phase::Boot),
        count(Phase::Compile),
        order.len() - count(Phase::Realm) - count(Phase::Boot) - count(Phase::Compile)
    );
    write_lines(output, &out).map_err(|error| format!("{output}: {error}"))
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    let [input, output, bases @ ..] = args.as_slice() else {
        eprintln!("usage: phase-order <order-in> <order-out> <callgrind-base>...");
        return ExitCode::from(USAGE_EXIT);
    };
    match run(input, output, bases) {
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
    fn crate_hashes_and_lto_suffixes_are_stable() {
        assert_eq!(
            stable("_RNvCs1qBedkSY2sM_4core3foo.llvm.123"),
            "_RNvCs_4core3foo"
        );
        assert_eq!(stable("plain"), "plain");
    }

    #[test]
    fn regions_follow_the_lifetime_and_put_the_smallest_programs_code_first() {
        let at = |lifetime, parts: &[u32]| Placement {
            lifetime,
            starts: false,
            parts: parts.to_vec(),
        };
        let placements = HashMap::from([
            ("a".to_owned(), at(Phase::Boot, &[1])),
            ("r".to_owned(), at(Phase::Realm, &[1])),
            ("b".to_owned(), at(Phase::Run, &[2])),
            ("c".to_owned(), at(Phase::Compile, &[1])),
            ("e".to_owned(), at(Phase::Run, &[0, 2])),
            (
                "s".to_owned(),
                Placement {
                    starts: true,
                    ..at(Phase::Realm, &[0])
                },
            ),
        ]);
        let mut placements = placements;
        placements.insert(
            "_Rt".to_owned(),
            Placement {
                starts: true,
                ..at(Phase::Run, &[0])
            },
        );
        let out = partition(&["r", "a", "b", "c", "d", "e", "s"], &placements);
        assert_eq!(
            out,
            [
                "s",
                "_Rt",
                PAGES_REGISTERED,
                "e",
                "b",
                "d",
                RUN_TEXT_END,
                ENTRY_COMPILED,
                "c",
                COMPILE_TEXT_END,
                BOOT_DONE,
                "a",
                BOOT_TEXT_END,
                REALM_BUILT,
                "r"
            ]
        );
    }

    #[test]
    fn unprofiled_symbols_keep_their_prior_phase_region() {
        let empty = HashMap::new();
        let out = partition(
            &[
                "run_sym",
                RUN_TEXT_END,
                ENTRY_COMPILED,
                "compile_sym",
                COMPILE_TEXT_END,
                BOOT_DONE,
                "boot_sym",
                BOOT_TEXT_END,
                REALM_BUILT,
                "realm_sym",
            ],
            &empty,
        );
        assert_eq!(
            out,
            [
                PAGES_REGISTERED,
                "run_sym",
                RUN_TEXT_END,
                ENTRY_COMPILED,
                "compile_sym",
                COMPILE_TEXT_END,
                BOOT_DONE,
                "boot_sym",
                BOOT_TEXT_END,
                REALM_BUILT,
                "realm_sym",
            ]
        );
    }
}
