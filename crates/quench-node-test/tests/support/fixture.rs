//! Declares the `#[test]` for one regression fixture, `fixtures/regressions/<name>.js`, run by
//! the suite's `run_regression`.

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
