//! The DSL sources: everything above the kernel is written here (decision 18). Each source is
//! a module of top-level forms; `boot` loads them in order into a machine.

use crate::eval::run;
use crate::kernel::{Fault, Machine};

/// The DSL modules, in load order.
pub static SOURCES: &[(&str, &str)] = &[
    ("prelude", include_str!("../dsl/prelude.qc")),
    ("interp", include_str!("../dsl/interp.qc")),
    ("pe", include_str!("../dsl/pe.qc")),
    ("pe-lazy", include_str!("../dsl/pe-lazy.qc")),
    ("lua", include_str!("../dsl/lua.qc")),
    ("lua-lower", include_str!("../dsl/lua-lower.qc")),
];

/// The text of module `name` (`SOURCES`, or a test module under `tests/`): the built-in copy,
/// or the file on disk under `QUENCH_DEV=qc-live` so QuenchCode edits need no Rust rebuild.
#[must_use]
pub fn source(name: &str, built_in: &'static str) -> std::borrow::Cow<'static, str> {
    if !crate::trace::dev("qc-live") {
        return built_in.into();
    }
    let path = format!("{}/{name}.qc", live_dir());
    std::fs::read_to_string(&path).map_or_else(
        |e| {
            eprintln!("qc-live: cannot read {path} ({e}); using the built-in copy");
            built_in.into()
        },
        Into::into,
    )
}

/// Where `qc-live` reads QuenchCode from: `QUENCH_QC_DIR`, else this crate's `dsl/`.
#[must_use]
pub fn live_dir() -> String {
    std::env::var("QUENCH_QC_DIR").unwrap_or_else(|_| concat!(env!("CARGO_MANIFEST_DIR"), "/dsl").to_owned())
}

/// A machine with every DSL module loaded.
pub fn boot() -> Result<Machine, (&'static str, Fault)> {
    let mut m = Machine::default();
    for (name, src) in SOURCES {
        run(&mut m, &source(name, src)).map_err(|f| (*name, f))?;
    }
    Ok(m)
}

/// The DSL test modules, in order (`tests/*.qc`): each runs on a fresh booted machine.
pub static TESTS: &[(&str, &str)] = &[
    ("tests/prelude", include_str!("../dsl/tests/prelude.qc")),
    ("tests/interp", include_str!("../dsl/tests/interp.qc")),
    ("tests/pe", include_str!("../dsl/tests/pe.qc")),
    ("tests/lua", include_str!("../dsl/tests/lua.qc")),
    ("tests/futamura", include_str!("../dsl/tests/futamura.qc")),
];

/// Modules that only the test machines load (after `boot`, before each test module): the
/// partial evaluator `mix`, which the production DSL never needs.
pub static TEST_SUPPORT: &[(&str, &str)] = &[("mix", include_str!("../dsl/mix.qc"))];

/// Runs every DSL test module; `Err` names the first failing module and its fault.
pub fn run_tests() -> Result<usize, String> {
    for (name, src) in TESTS {
        let mut m = boot().map_err(|(module, f)| format!("boot {module}: {f:?}"))?;
        for (support, text) in TEST_SUPPORT {
            run(&mut m, &source(support, text)).map_err(|f| format!("support {support}: {f:?}"))?;
        }
        if let Err(f) = run(&mut m, &source(name, src)) {
            let shown = match f {
                Fault::User(t) => crate::read::print(&m.store, t),
                other => format!("{other:?}"),
            };
            return Err(format!("dsl test {name}: {shown}"));
        }
    }
    Ok(TESTS.len())
}

#[cfg(test)]
mod tests {
    #[test]
    fn dsl_test_modules_pass() {
        if let Err(e) = super::run_tests() {
            panic!("{e}");
        }
    }
}
