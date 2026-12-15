//! Declares the `#[test]`s for the child-process suites: one regression fixture,
//! `fixtures/regressions/<name>.js`, run by `run_regression`, or one Node test, `node-tests/<file>`.

macro_rules! regression {
    ($name:ident) => {
        #[test]
        fn $name() {
            run_regression(include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/tests/fixtures/regressions/",
                stringify!($name),
                ".js"
            )));
        }
    };
}

/// Declares the `#[test]` that compares `node-tests/<file>` under Node and Quench with `flags`.
macro_rules! node_test {
    ($name:ident, $file:literal) => {
        node_test!($name, $file, &[]);
    };
    ($name:ident, $file:literal, $flags:expr) => {
        #[test]
        fn $name() {
            compare_node_source(
                include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/node-tests/", $file)),
                $flags,
                std::time::Duration::from_secs(15),
            );
        }
    };
}
