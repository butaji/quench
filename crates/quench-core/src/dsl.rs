//! The DSL sources: everything above the kernel is written here (decision 18). The modules are
//! listed in `dsl/modules.txt`; `boot` loads the production ones, in order, into a machine.

use std::borrow::Cow;
use std::time::{Duration, Instant};

use crate::dsl_manifest;
pub use crate::dsl_manifest::Kind;
use crate::eval::run;
use crate::kernel::{Fault, Machine};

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

/// Runs the DSL test modules named in `only` (a name as in the manifest, or without its `tests/`
/// prefix; all of them when `only` is empty). Each module boots its own machine in its own
/// thread, so the modules run in parallel. Results come in manifest order, and `Err` names the
/// first failing module in that order.
pub fn run_tests(only: &[&str]) -> Result<Vec<(String, Duration)>, String> {
    let tests: Vec<Module> = modules(Kind::Test).into_iter().filter(|t| selected(&t.name, only)).collect();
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
    if let Err(f) = run(&mut m, &test.text) {
        let shown = match f {
            Fault::User(t) => crate::read::print(&m.store, t),
            other => format!("{other:?}"),
        };
        return Err(format!("dsl test {}: {shown}", test.name));
    }
    Ok(started.elapsed())
}

fn selected(name: &str, only: &[&str]) -> bool {
    only.is_empty() || only.iter().any(|&wanted| name == wanted || name.strip_prefix("tests/") == Some(wanted))
}

#[cfg(test)]
mod tests {
    #[test]
    fn dsl_test_modules_pass() {
        if let Err(e) = super::run_tests(&[]) {
            panic!("{e}");
        }
    }
}
