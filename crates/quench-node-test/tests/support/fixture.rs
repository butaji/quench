//! One shared regression fixture per test.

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
