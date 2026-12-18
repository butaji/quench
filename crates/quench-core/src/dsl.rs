//! The DSL sources: everything above the kernel is written here (decision 18). The modules are
//! listed in `dsl/modules.txt`; `boot` loads the production ones, in order, into a machine.

use std::borrow::Cow;
use std::time::{Duration, Instant};

use crate::dsl_manifest;
pub use crate::dsl_manifest::Kind;
use crate::eval::run;
use crate::kernel::{Fault, Machine};
use crate::term::T;

include!(concat!(env!("OUT_DIR"), "/dsl_built_in.rs"));

/// One DSL module: its manifest name and its text.
pub struct Module {
    pub name: Cow<'static, str>,
    pub text: Cow<'static, str>,
}

/// The modules of `kind`, in manifest order: the built-in copies, or under `QUENCH_DEV=qc-live`
/// the manifest and the files read from disk, so QuenchCode edits and new modules need no Rust
/// rebuild.
#[must_use]
pub fn modules(kind: Kind) -> Vec<Module> {
    if crate::trace::dev("qc-live") { live_modules(kind) } else { built_in_modules(kind) }
}

fn built_in_modules(kind: Kind) -> Vec<Module> {
    BUILT_IN
        .iter()
        .filter(|(k, _, _)| *k == kind)
        .map(|&(_, name, text)| Module { name: name.into(), text: text.into() })
        .collect()
}

/// The manifest's modules of `kind` read under `qc-live`. A missing manifest falls back to the
/// built-in list; a module whose file is missing uses its built-in copy, and fails without one.
fn live_modules(kind: Kind) -> Vec<Module> {
    let path = format!("{}/modules.txt", live_dir());
    let Ok(text) = std::fs::read_to_string(&path) else {
        eprintln!("qc-live: cannot read {path}; using the built-in modules");
        return built_in_modules(kind);
    };
    let entries = dsl_manifest::parse(&text).unwrap_or_else(|e| panic!("qc-live: {path}: {e}"));
    entries
        .into_iter()
        .filter(|entry| entry.kind == kind)
        .map(|entry| Module { name: entry.name.to_owned().into(), text: live_text(entry.name).into() })
        .collect()
}

fn live_text(name: &str) -> String {
    let path = format!("{}/{name}.qc", live_dir());
    std::fs::read_to_string(&path).unwrap_or_else(|e| match BUILT_IN.iter().find(|(_, module, _)| *module == name) {
        Some((_, _, text)) => {
            eprintln!("qc-live: cannot read {path} ({e}); using the built-in copy");
            (*text).to_owned()
        }
        None => panic!("qc-live: cannot read {path}: {e}"),
    })
}

/// Where `qc-live` reads QuenchCode from: `QUENCH_QC_DIR`, else this crate's `dsl/`.
#[must_use]
pub fn live_dir() -> String {
    std::env::var("QUENCH_QC_DIR").unwrap_or_else(|_| concat!(env!("CARGO_MANIFEST_DIR"), "/dsl").to_owned())
}

/// A machine with every production module loaded. `Err` names the module that fails.
pub fn boot() -> Result<Machine, (String, Fault)> {
    let mut m = Machine::default();
    for module in modules(Kind::Source) {
        run(&mut m, &module.text).map_err(|f| (module.name.into_owned(), f))?;
    }
    Ok(m)
}

/// Stack for a test module's thread: the evaluator recurses in the partial evaluator and printer.
const TEST_STACK: usize = 64 << 20;

/// Runs the DSL test modules: the `test` ones, plus the `slow` ones when `all` or when `only` names
/// them; `only` restricts to the named ones (as in the manifest, or without their `tests/` prefix).
/// Each module boots its own machine in its own thread, so the modules run in parallel. Results come
/// in manifest order, and `Err` names the first failing module in that order.
pub fn run_tests(only: &[&str], all: bool) -> Result<Vec<(String, Duration)>, String> {
    let mut candidates = modules(Kind::Test);
    if all || !only.is_empty() {
        candidates.extend(modules(Kind::Slow));
    }
    let tests: Vec<Module> = candidates.into_iter().filter(|t| selected(&t.name, only)).collect();
    for wanted in only {
        if !tests.iter().any(|t| selected(&t.name, &[wanted])) {
            return Err(format!("no test module named {wanted}"));
        }
    }
    if tests.is_empty() {
        return Err("no test modules".into());
    }
    let support = modules(Kind::Support);
    std::thread::scope(|scope| {
        let handles: Vec<_> = tests
            .iter()
            .map(|test| {
                std::thread::Builder::new()
                    .stack_size(TEST_STACK)
                    .spawn_scoped(scope, || run_test(test, &support))
                    .map_err(|e| format!("cannot start test {}: {e}", test.name))
            })
            .collect::<Result<_, _>>()?;
        handles
            .into_iter()
            .zip(&tests)
            .map(|(handle, test)| {
                let timing = handle.join().unwrap_or_else(|_| Err(format!("dsl test {}: panicked", test.name)))?;
                Ok((test.name.to_string(), timing))
            })
            .collect()
    })
}

/// One test module on a freshly booted machine with the support modules loaded: its time.
fn run_test(test: &Module, support: &[Module]) -> Result<Duration, String> {
    let started = Instant::now();
    let mut m = boot().map_err(|(module, f)| format!("boot {module}: {f:?}"))?;
    for module in support {
        run(&mut m, &module.text).map_err(|f| format!("support {}: {f:?}", module.name))?;
    }
    let mut forms = Vec::new();
    let outcome = if crate::trace::on("checks") {
        run_timed(&mut m, &test.text, &mut forms).map(drop)
    } else {
        run(&mut m, &test.text).map(drop)
    };
    if let Err(f) = outcome {
        let shown = match f {
            Fault::User(t) => crate::read::print(&m.store, t),
            other => format!("{other:?}"),
        };
        return Err(format!("dsl test {}: {shown}", test.name));
    }
    report_slowest(&test.name, &mut forms);
    Ok(started.elapsed())
}

/// `run`, timing each top-level form: `times` gets its printed head (cut to a line) and its time.
pub fn run_timed(m: &mut Machine, src: &str, times: &mut Vec<(String, std::time::Duration)>) -> Result<T, Fault> {
    let forms = crate::read::read_all(&mut m.store, src).map_err(|_| Fault::Syntax(m.store.nil))?;
    let pins = m.pinned.len();
    m.pinned.extend_from_slice(&forms);
    let mut last = m.store.nil;
    for form in forms {
        let label: String = crate::read::print(&m.store, form).chars().take(LABEL_CHARS).collect();
        let started = std::time::Instant::now();
        let mut budget = crate::eval::EXPAND_BUDGET;
        let form = crate::rule::rewrite(m, form, &mut budget);
        last = match crate::eval::eval(m, form) {
            Ok(v) => v,
            Err(f) => {
                m.pinned.truncate(pins);
                return Err(f);
            }
        };
        times.push((label, started.elapsed()));
        m.pinned.push(last);
    }
    m.pinned.truncate(pins);
    Ok(last)
}

/// How much of a top-level form's printed text names it in timing reports.
const LABEL_CHARS: usize = 100;

/// The five slowest top-level forms of module `name`, on stderr (`QUENCH_TRACE=checks`).
fn report_slowest(name: &str, forms: &mut [(String, Duration)]) {
    forms.sort_by(|a, b| b.1.cmp(&a.1));
    for (label, time) in forms.iter().take(TOP_FORMS) {
        eprintln!("check {name} {:>8} ms  {label}", time.as_millis());
    }
}

/// How many forms `QUENCH_TRACE=checks` reports per module.
const TOP_FORMS: usize = 5;

fn selected(name: &str, only: &[&str]) -> bool {
    only.is_empty() || only.iter().any(|&wanted| name == wanted || name.strip_prefix("tests/") == Some(wanted))
}

#[cfg(test)]
mod tests {
    #[test]
    fn dsl_test_modules_pass() {
        if let Err(e) = super::run_tests(&[], true) {
            panic!("{e}");
        }
    }
}
