//! The DSL sources: everything above the kernel is written here (decision 18). Each source is
//! a module of top-level forms; `boot` loads them in order into a machine.

use crate::eval::run;
use crate::kernel::{Fault, Machine};

/// The DSL modules, in load order.
pub static SOURCES: &[(&str, &str)] = &[
    ("prelude", include_str!("../dsl/prelude.qc")),
    ("interp", include_str!("../dsl/interp.qc")),
    ("pe", include_str!("../dsl/pe.qc")),
    ("lua", include_str!("../dsl/lua.qc")),
];

/// A machine with every DSL module loaded.
pub fn boot() -> Result<Machine, (&'static str, Fault)> {
    let mut m = Machine::default();
    for (name, src) in SOURCES {
        run(&mut m, src).map_err(|f| (*name, f))?;
    }
    Ok(m)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every DSL test module runs on a booted machine; a `fail!` (from `check`) fails it.
    static TESTS: &[(&str, &str)] = &[
        ("prelude", include_str!("../dsl/tests/prelude.qc")),
        ("interp", include_str!("../dsl/tests/interp.qc")),
        ("pe", include_str!("../dsl/tests/pe.qc")),
        ("lua", include_str!("../dsl/tests/lua.qc")),
    ];

    #[test]
    fn dsl_test_modules_pass() {
        for (name, src) in TESTS {
            let mut m = boot().unwrap_or_else(|(module, f)| panic!("boot {module}: {f:?}"));
            if let Err(f) = run(&mut m, src) {
                let shown = match f {
                    Fault::User(t) => crate::read::print(&m.store, t),
                    other => format!("{other:?}"),
                };
                panic!("dsl test {name}: {shown}");
            }
        }
    }
}
