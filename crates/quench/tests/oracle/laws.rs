//! The laws of the reactive typed partial evaluator, as data. Each `LAWS` row names a law and the check that decides it
//! on one program; a check answers `Holds`, `NotApplicable` (the law's premise is absent), `Unverified` (the premise is
//! present but the trace lacks the record that would decide it), or a `Violation`. One test runs every row over every
//! program and reports all violations together.
//!
//! Law 1, `SameAnswer`: every depth cap observes what the interpreter observes (`Depth::Zero`).
//! Law 1, `Identity`: a program that installs nothing by default changes nothing at any cap.
//! Law 1, `Composition`: two fresh scopes of a program run as the concatenation of its outputs, at every cap.
//! Law 2, `OnlyChanged`: each retirement follows a changed generation (a mutation); no retirement without one.
//! Law 3, `Pays`: each installed unit's run count times its saving covers its threshold.
//! Functor, `FunctorIdentity`: a trailing no-op statement changes neither the answer nor the installs, at every cap.
//! Functor, `FunctorComposition`: `h = x => f(g(x))` over two copies of a program, at every cap, prints what calling
//! `g` then `f` prints.
//! Jones, `JonesExact`: a residual its type claims exact keeps no exit edge, and each code's typed exit census equals the
//! edges it keeps; the reported total equals the type census's total.
//! Lens, `LensLaws`: a program that retires mid-loop (a `QUENCH_RETIRE`, so a frame is leaves and resumes through its
//! `FrameMap` lens) prints the oracle's output at every cap: GetPut at the program level.
use super::{ARGUMENT, Interpreter, Program, disagreement_report, finished, outcome, source_path, tiers};
use quench_rows::oracle::{Observation, Outcome, Run, RunDyn, Source, differ};
use std::collections::BTreeMap;
use std::process::Command;

/// One law of the partial evaluator.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Law {
    SameAnswer,
    Identity,
    Composition,
    OnlyChanged,
    Pays,
    FunctorIdentity,
    FunctorComposition,
    JonesExact,
    LensLaws,
}

/// What a check found on one program, when the law did not break.
#[derive(Debug, PartialEq, Eq)]
pub enum Verdict {
    Holds,
    /// The law's premise is absent for this program (for example, no code is installed, so nothing can retire).
    NotApplicable(&'static str),
    /// The premise holds, but the trace lacks the record that would decide the law.
    Unverified(&'static str),
}

/// A law broken by one program, with what the check saw.
#[derive(Debug)]
pub struct Violation {
    law: Law,
    program: String,
    detail: String,
}

impl Violation {
    fn render(&self) -> String {
        format!("{:?} {}: {}", self.law, self.program, self.detail)
    }
}

type Check = fn(&Program) -> Result<Verdict, Violation>;

/// Every law and its check. A check is pure over the program; it runs the binary and reads its trace, nothing else.
pub const LAWS: &[(Law, Check)] = &[
    (Law::SameAnswer, same_answer),
    (Law::Identity, identity),
    (Law::Composition, composition),
    (Law::OnlyChanged, only_changed),
    (Law::Pays, pays),
    (Law::FunctorIdentity, functor_identity),
    (Law::FunctorComposition, functor_composition),
    (Law::JonesExact, jones_exact),
    (Law::LensLaws, lens_laws),
];

/// The trace records the laws read, all under `QUENCH_TRACE=jones,laws`. `QUENCH_BJIT_EXITS` is printed once per
/// installed body or region (`compiled/checks_certificate.rs`); `QUENCH_RETIRE` once per retirement, after its
/// generation bump (`code_dependencies/readers.rs`); `QUENCH_INSTALL` once per optimizing install (`tier_machine.rs`).
const INSTALL: &str = "QUENCH_BJIT_EXITS";
const RETIRE_RECORD: &str = "QUENCH_RETIRE";
const INSTALL_RECORD: &str = "QUENCH_INSTALL";

/// The runtime caps an install census runs under. AOT has no install event (its image is built ahead), so its output
/// is covered by `SameAnswer` alone.
const CAP_FLAGS: [&str; 3] = ["--no-jit", "--b-jit", "--u-jit"];

/// A traced run: what the program observed, and the `QUENCH_` report lines printed on stderr.
struct Traced {
    observation: Observation,
    trace: Vec<String>,
}

fn judge(law: Law, program: &Program, breaches: Vec<String>) -> Result<Verdict, Violation> {
    if breaches.is_empty() {
        return Ok(Verdict::Holds);
    }
    Err(Violation {
        law,
        program: program.path.display().to_string(),
        detail: breaches.join("; "),
    })
}

/// Runs `source` under `flag` with `QUENCH_TRACE=jones,laws` and the synchronous compile, so every install is traced.
fn traced_run(flag: &str, source: Source<'_>) -> Traced {
    let path = source_path(&format!("traced{}", flag.trim_start_matches('-')), source);
    std::fs::write(&path, source.text).expect("write program");
    let output = Command::new(env!("CARGO_BIN_EXE_quench"))
        .args(std::iter::once(flag).filter(|flag| !flag.is_empty()))
        .arg(&path)
        .arg(ARGUMENT)
        .env_remove("NODE_OPTIONS")
        .env("QUENCH_TRACE", "jones,laws")
        .env("QUENCH_DEV", "sync-compile")
        .output()
        .expect("run quench");
    let stderr = String::from_utf8_lossy(&output.stderr);
    Traced {
        observation: Observation {
            output: String::from_utf8_lossy(&output.stdout).into_owned(),
            outcome: outcome(output.status, &stderr),
        },
        trace: stderr.lines().filter(|line| line.starts_with("QUENCH_")).map(str::to_owned).collect(),
    }
}

/// The oracle and every tier, the oracle first: every depth cap a run may use.
fn caps() -> Vec<&'static dyn RunDyn> {
    std::iter::once(&Interpreter as &'static dyn RunDyn).chain(tiers()).collect()
}

fn installs(trace: &[String]) -> usize {
    trace.iter().filter(|line| line.starts_with(INSTALL)).count()
}

/// The value after `key` in a trace line's whitespace-separated tokens.
fn token<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    line.split_whitespace().find_map(|token| token.strip_prefix(key))
}

/// The number after `key` in a trace line.
fn field(line: &str, key: &str) -> Option<u64> {
    token(line, key)?.parse().ok()
}

fn same_answer(program: &Program) -> Result<Verdict, Violation> {
    let source = program.source();
    if program.v8 && !finished(&Interpreter.run(source)) {
        let breach = "the oracle did not finish its V8 bench".to_owned();
        return judge(Law::SameAnswer, program, vec![breach]);
    }
    let differing = differ(&Interpreter, &tiers(), source);
    let breaches = if differing.is_empty() {
        Vec::new()
    } else {
        vec![disagreement_report(program, &differing)]
    };
    judge(Law::SameAnswer, program, breaches)
}

fn identity(program: &Program) -> Result<Verdict, Violation> {
    let source = program.source();
    let default = traced_run("", source);
    if installs(&default.trace) > 0 {
        return Ok(Verdict::NotApplicable("installs code by default: the program has hot code"));
    }
    let oracle = Interpreter.run(source);
    let mut breaches: Vec<String> = identity_breach("", &oracle, &default).into_iter().collect();
    breaches.extend(CAP_FLAGS.iter().filter_map(|flag| identity_breach(flag, &oracle, &traced_run(flag, source))));
    judge(Law::Identity, program, breaches)
}

/// A cap breaks identity when its observation differs from the oracle's, or it installs code for a program without
/// hot code.
fn identity_breach(flag: &str, oracle: &Observation, run: &Traced) -> Option<String> {
    let installed = installs(&run.trace);
    if run.observation != *oracle {
        Some(format!("{flag:?}: observed {:?}, the oracle observed {oracle:?}", run.observation))
    } else {
        (installed > 0).then(|| format!("{flag:?}: {installed} installs for a program without hot code"))
    }
}

fn composition(program: &Program) -> Result<Verdict, Violation> {
    let source = program.source();
    if let Some(reason) = composable_skip(program) {
        return Ok(Verdict::NotApplicable(reason));
    }
    let alone = Interpreter.run(source);
    if !matches!(alone.outcome, Outcome::Returned(_)) {
        return Ok(Verdict::NotApplicable("the program does not return when run alone"));
    }
    let scoped = scoped(source.text);
    let twice = format!("{scoped}\n{scoped}");
    let composed = Source { text: &twice, extension: source.extension };
    let expected = format!("{}{}", alone.output, alone.output);
    let breaches = caps()
        .into_iter()
        .filter_map(|run| {
            let observed = run.run_dyn(composed);
            let agrees = observed.output == expected && observed.outcome == alone.outcome;
            let declined = matches!(observed.outcome, Outcome::Refused(_));
            (!agrees && !declined).then(|| format!("{:?}: composed {observed:?}, expected output {expected:?}", run.tier()))
        })
        .collect();
    judge(Law::Composition, program, breaches)
}

/// A program in its own function scope, so a second copy shares no binding with the first.
fn scoped(text: &str) -> String {
    format!("(function () {{\n{text}\n}})();")
}

fn composable_skip(program: &Program) -> Option<&'static str> {
    let source = program.source();
    if program.v8 {
        Some("a V8 bench")
    } else if !matches!(source.extension, "js" | "cjs") {
        Some("not a script")
    } else if source.text.lines().any(|line| line.starts_with("import ") || line.starts_with("export ")) {
        Some("module syntax does not nest in a scope")
    } else {
        None
    }
}

fn only_changed(program: &Program) -> Result<Verdict, Violation> {
    let traced = traced_run("", program.source());
    if installs(&traced.trace) == 0 {
        return Ok(Verdict::NotApplicable("nothing is installed, so nothing can retire"));
    }
    let retires: Vec<&String> = traced.trace.iter().filter(|line| line.starts_with(RETIRE_RECORD)).collect();
    if retires.is_empty() {
        return Ok(Verdict::NotApplicable("nothing is retired"));
    }
    judge(Law::OnlyChanged, program, unchanged_retires(&retires))
}

/// The `<space>:<owner>` a `QUENCH_RETIRE` line's `dep=` names.
fn dependency(line: &str) -> Option<(u64, u64)> {
    let (space, owner) = token(line, "dep=")?.split_once(':')?;
    Some((space.parse().ok()?, owner.parse().ok()?))
}

/// Each `QUENCH_RETIRE dep=S:O generation=G` follows a bump of dependency `(S, O)` to a generation above its last
/// one. A retirement that names no advance (or a malformed line) breaks the law.
fn unchanged_retires(retires: &[&String]) -> Vec<String> {
    let mut last: BTreeMap<(u64, u64), u64> = BTreeMap::new();
    let mut breaches = Vec::new();
    for line in retires {
        let (Some(dep), Some(generation)) = (dependency(line), field(line, "generation=")) else {
            breaches.push(format!("malformed retirement: {line}"));
            continue;
        };
        let previous = last.insert(dep, generation).unwrap_or(0);
        if generation <= previous {
            breaches.push(format!("dep {dep:?} retired at generation {generation} after {previous}: no change"));
        }
    }
    breaches
}

fn pays(program: &Program) -> Result<Verdict, Violation> {
    let traced = traced_run("", program.source());
    let records: Vec<&String> = traced.trace.iter().filter(|line| line.starts_with(INSTALL_RECORD)).collect();
    if records.is_empty() {
        return Ok(if installs(&traced.trace) == 0 {
            Verdict::NotApplicable("nothing is installed")
        } else {
            Verdict::Unverified("installs are not traced as QUENCH_INSTALL (no admission decision printed)")
        });
    }
    let breaches = records.into_iter().filter_map(|line| unpaid(line)).collect();
    judge(Law::Pays, program, breaches)
}

/// An install record that does not cover its threshold: `runs x saving < threshold`, all in Ir. `threshold=never`
/// is covered by no run count.
fn unpaid(line: &str) -> Option<String> {
    let (Some(runs), Some(saving)) = (field(line, "runs="), field(line, "saving=")) else {
        return Some(format!("malformed install: {line}"));
    };
    if token(line, "threshold=") == Some("never") {
        return Some(format!("{runs} runs toward a threshold of never"));
    }
    let Some(threshold) = field(line, "threshold=") else {
        return Some(format!("malformed install: {line}"));
    };
    let gained = u128::from(runs) * u128::from(saving);
    (gained < u128::from(threshold))
        .then(|| format!("{runs} runs x {saving} saving = {gained} < threshold {threshold}"))
}

/// `program` with an empty statement after it: the algebra's unit, a no-op row. It must change nothing observable.
fn functor_identity(program: &Program) -> Result<Verdict, Violation> {
    let source = program.source();
    if program.v8 {
        return Ok(Verdict::NotApplicable("a V8 bench"));
    }
    let with_noop = format!("{}\n;", source.text);
    let noop = Source { text: &with_noop, extension: source.extension };
    let breaches = std::iter::once("")
        .chain(CAP_FLAGS)
        .filter_map(|flag| identity_residual_breach(flag, &traced_run(flag, source), &traced_run(flag, noop)))
        .collect();
    judge(Law::FunctorIdentity, program, breaches)
}

/// A no-op row breaks identity when it changes the answer, or adds or removes a residual install.
fn identity_residual_breach(flag: &str, bare: &Traced, with_noop: &Traced) -> Option<String> {
    if bare.observation != with_noop.observation {
        Some(format!("{flag:?}: the no-op changed {:?} to {:?}", bare.observation, with_noop.observation))
    } else {
        let (before, after) = (installs(&bare.trace), installs(&with_noop.trace));
        (before != after).then(|| format!("{flag:?}: {before} installs bare, {after} with the no-op"))
    }
}

/// The runs a Jones census reads: the default mode and the two JIT caps (the interpreter cap installs no residual).
const JONES_FLAGS: [&str; 3] = ["", "--b-jit", "--u-jit"];

/// The last `QUENCH_BJIT_EXITS` report of each code: a recompile reports the same key, and the code that stays
/// installed is the last one.
fn latest_per_code(trace: &[String]) -> BTreeMap<String, String> {
    trace
        .iter()
        .filter(|line| line.starts_with(INSTALL))
        .map(|line| (code_key(line), line.clone()))
        .collect()
}

/// A code's function, kind and first PC: the key a recompile of the same code reports.
fn code_key(line: &str) -> String {
    line.split_whitespace().skip(1).take(3).collect::<Vec<_>>().join(" ")
}

/// One census line that breaks the typed census: a malformed line, a class the census does not name, a line its type
/// claims exact that keeps an edge, or a typed census that disagrees with the edges the line keeps.
fn census_breach(line: &str) -> Option<String> {
    let (Some(exits), Some(typed)) = (field(line, "exits="), field(line, "typed=")) else {
        return Some(format!("malformed census: {line}"));
    };
    match token(line, "class=") {
        Some("exact") if exits != 0 => Some(format!("claimed exact, keeps {exits} exit edge(s): {line}")),
        Some("exact" | "exiting") if typed == exits => None,
        Some("exact" | "exiting") => Some(format!("typed census {typed} for {exits} exit edge(s): {line}")),
        _ => Some(format!("unknown class: {line}")),
    }
}

/// The breaches of one run: each line's census, and the reported total of edges against the type census's total.
fn census_breaches(flag: &str, codes: &BTreeMap<String, String>) -> Vec<String> {
    let mut breaches: Vec<String> = codes.values().filter_map(|line| census_breach(line)).collect();
    let observed: u64 = codes.values().filter_map(|line| field(line, "exits=")).sum();
    let typed: u64 = codes.values().filter_map(|line| field(line, "typed=")).sum();
    if observed != typed {
        breaches.push(format!("{flag:?}: reported total {observed} exit edges, the type census {typed}"));
    }
    breaches
}

/// `JonesExact` over every installed code of each Jones run: a residual claimed exact keeps no exit edge, and the typed
/// census agrees with the edges kept. A program that installs no code has nothing to census.
fn jones_exact(program: &Program) -> Result<Verdict, Violation> {
    let mut breaches = Vec::new();
    let mut installed = false;
    for flag in JONES_FLAGS {
        let codes = latest_per_code(&traced_run(flag, program.source()).trace);
        installed |= !codes.is_empty();
        breaches.extend(census_breaches(flag, &codes));
    }
    if !installed {
        return Ok(Verdict::NotApplicable("no compiled code is installed"));
    }
    judge(Law::JonesExact, program, breaches)
}

/// A program that retires mid-loop resumes through its leaves' `FrameMap` lens: every cap must print what the oracle
/// prints. A program that never retires has no leave to check.
fn lens_laws(program: &Program) -> Result<Verdict, Violation> {
    let source = program.source();
    if !traced_run("", source).trace.iter().any(|line| line.starts_with(RETIRE_RECORD)) {
        return Ok(Verdict::NotApplicable("no retirement mid-loop, so no leave is resumed"));
    }
    let oracle = Interpreter.run(source);
    let breaches = std::iter::once("")
        .chain(CAP_FLAGS)
        .filter_map(|flag| {
            let run = traced_run(flag, source);
            (run.observation != oracle).then(|| format!("{flag:?}: resumed to {:?}, the oracle observed {oracle:?}", run.observation))
        })
        .collect();
    judge(Law::LensLaws, program, breaches)
}

/// `h = x => f(g(x))` where `f` and `g` are two copies of the program as one-argument functions. The composition
/// crosses two call boundaries, which the scoped `composition` check does not.
fn functor_composed(text: &str) -> String {
    format!("const g = (x) => {{\n{text}\n}};\nconst f = (x) => {{\n{text}\n}};\nconst h = (x) => f(g(x));\nh(0);")
}

fn functor_composition(program: &Program) -> Result<Verdict, Violation> {
    let source = program.source();
    if let Some(reason) = composable_skip(program) {
        return Ok(Verdict::NotApplicable(reason));
    }
    let alone = Interpreter.run(source);
    if !matches!(alone.outcome, Outcome::Returned(_)) {
        return Ok(Verdict::NotApplicable("the program does not return when run alone"));
    }
    let composed_text = functor_composed(source.text);
    let composed = Source { text: &composed_text, extension: source.extension };
    let expected = format!("{}{}", alone.output, alone.output);
    let breaches = caps()
        .into_iter()
        .filter_map(|run| {
            let observed = run.run_dyn(composed);
            let agrees = observed.output == expected;
            let declined = matches!(observed.outcome, Outcome::Refused(_));
            let printed = observed.output;
            let tier = run.tier();
            (!agrees && !declined).then(|| format!("{tier:?}: composed printed {printed:?}, expected {expected:?}"))
        })
        .collect();
    judge(Law::FunctorComposition, program, breaches)
}

/// Every law over every program, all violations reported together. Unverified laws are summarized once per reason.
#[test]
fn every_law_holds_for_every_program() {
    let programs = super::corpus();
    let mut violations = Vec::new();
    let mut unverified: BTreeMap<String, usize> = BTreeMap::new();
    for program in &programs {
        for (law, check) in LAWS {
            match check(program) {
                Ok(Verdict::Unverified(reason)) => *unverified.entry(format!("{law:?}: {reason}")).or_default() += 1,
                Ok(_) => {}
                Err(violation) => violations.push(violation.render()),
            }
        }
    }
    for (reason, count) in &unverified {
        eprintln!("unverified in {count} program(s), {reason}");
    }
    assert!(
        violations.is_empty(),
        "{} law violations over {} programs:\n\n{}",
        violations.len(),
        programs.len(),
        violations.join("\n\n")
    );
}
