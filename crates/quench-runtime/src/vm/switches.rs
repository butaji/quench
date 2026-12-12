//! The boolean `QUENCH_*` A/B and diagnostic switches, each read from the environment once and
//! named here, so a run's configuration is one list. A switch is on when its variable is set to
//! anything but `0`; every one defaults to off. (`trace` owns the named diagnostic channels and
//! development experiments, `QUENCH_TRACE` and `QUENCH_DEV`.)

/// Whether the environment variable `name` switches something on: set, and not `0`.
fn named(name: &str) -> bool {
    std::env::var_os(name).is_some_and(|value| value != "0")
}

/// Declares `fn $name() -> bool`, the switch on the environment variable `$var`, read on first
/// use and cached for the process: the one definition of the read every cached switch shares.
macro_rules! cached_switch {
    ($(#[$meta:meta])* $vis:vis fn $name:ident = $var:literal;) => {
        $(#[$meta])*
        $vis fn $name() -> bool {
            static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
            *ON.get_or_init(|| named($var))
        }
    };
}

cached_switch! {
    /// `QUENCH_KEEP_SYMBOLS`: an AOT image keeps its symbol table, unstripped by the strict link and by
    /// the staged image's offline symbol removal, so a profiler or debugger names the runtime's functions.
    pub fn keep_symbols = "QUENCH_KEEP_SYMBOLS";
}

cached_switch! {
    /// `QUENCH_TS_CHECKER_WAIT`: a TypeScript load waits for the type checker it spawned and installs
    /// the facts it wrote, instead of leaving them to a later run.
    pub fn ts_checker_wait = "QUENCH_TS_CHECKER_WAIT";
}

cached_switch! {
    /// `QUENCH_TEST_BUILD_SNAPSHOT`: the snapshot tests write the worker snapshots instead of
    /// restoring them.
    pub fn test_build_snapshot = "QUENCH_TEST_BUILD_SNAPSHOT";
}
