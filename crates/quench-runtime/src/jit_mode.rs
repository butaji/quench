//! The JIT depth cap a process runs under, and the flags that set it: the one place `--no-jit`,
//! `--b-jit` and `--u-jit` are defined. A cap is the maximum depth (`quench_rows::DepthCap`); the cost
//! layer chooses each function's depth at or below it. The run-time tier is BaseJIT (stencils, `Depth::Stencil`);
//! the residual program over full facts is `Depth::Full`; `quench compile` is `Depth::Closed`.
use crate::ExecutionMode;
pub use quench_rows::{Depth, DepthCap};

/// The modes a command line names, in tier order: the cap each runs under, the name that selects it
/// and reports give it, and its flag (none for the default). The default shares `U_JIT`'s cap, so a
/// cap alone does not name it: `mode_named` and `from_flag` are the lookups that tell them apart.
pub const MODES: [(DepthCap, &str, Option<&str>); 4] = [
    (DepthCap::NO_JIT, "no-jit", Some("--no-jit")),
    (DepthCap::B_JIT, "b-jit", Some("--b-jit")),
    (DepthCap::U_JIT, "u-jit", Some("--u-jit")),
    (DepthCap::DEFAULT, "default", None),
];

/// The cap a mode name selects (`no-jit`, `b-jit`, `u-jit`, `default`), or `None` for any other name.
pub fn mode_named(name: &str) -> Option<DepthCap> {
    MODES
        .iter()
        .find(|(_, own, _)| *own == name)
        .map(|(cap, _, _)| *cap)
}

/// The cap a command line flag sets, or `None` if the flag is not a JIT flag.
pub fn from_flag(flag: &str) -> Option<DepthCap> {
    MODES
        .iter()
        .find(|(_, _, own)| *own == Some(flag))
        .map(|(cap, _, _)| *cap)
}

/// Every JIT flag, in tier order: the list usage lines and `select` name.
pub fn flags() -> impl Iterator<Item = &'static str> {
    MODES.iter().filter_map(|(_, _, flag)| *flag)
}

/// The flag of the first mode that runs under `cap`; none if that mode has no flag.
pub fn flag_of(cap: DepthCap) -> Option<&'static str> {
    MODES
        .iter()
        .find(|(own, _, _)| *own == cap)
        .and_then(|(_, _, flag)| *flag)
}

/// The name reports give `cap`: the first mode that runs under it (`u-jit` for the default cap).
pub fn name(cap: DepthCap) -> &'static str {
    MODES
        .iter()
        .find(|(own, _, _)| *own == cap)
        .map_or("default", |(_, name, _)| name)
}

/// What `quench --print-modes` prints: one line per mode, its name then its flag (none for the default).
pub fn print_modes() {
    for (_, name, flag) in MODES {
        match flag {
            Some(flag) => println!("{name} {flag}"),
            None => println!("{name}"),
        }
    }
}

/// Whether `arg` has the shape of a JIT flag (`--no-jit`, `--b-jit`, the removed `--jit`, or an unknown `--x-jit`).
pub fn is_flag(arg: &str) -> bool {
    arg.starts_with("--") && arg.ends_with("-jit")
}

/// Record `flag` as the process's cap in `chosen`: an error message if a cap was already chosen or the flag
/// is the removed `--jit`.
pub fn select(chosen: &mut Option<DepthCap>, flag: &str) -> Result<(), String> {
    match (chosen.is_some(), from_flag(flag)) {
        (true, _) => Err("only one of --no-jit, --b-jit and --u-jit can be used".into()),
        (false, Some(cap)) => {
            *chosen = Some(cap);
            Ok(())
        }
        (false, None) if flag == "--jit" => Err(
            "--jit was removed: JIT is the default, and --no-jit selects the interpreter".into(),
        ),
        (false, None) => Err(format!(
            "unknown JIT flag {flag}: use --no-jit, --b-jit or --u-jit"
        )),
    }
}

/// The build controls whether a run-time compiler exists. On AArch64 a stitched
/// region entered mid-loop still starts its induction at zero (TOD-1202).
/// Ahead images may use their prebuilt bodies independently of this capability.
pub(crate) const BASE_AVAILABLE: bool = cfg!(all(feature = "jit", not(target_arch = "aarch64")));

/// Whether a run under `cap` may run `tier`: the one table every tier question reads.
pub fn allows(cap: DepthCap, tier: Tier) -> bool {
    match tier {
        // An AOT image's body is compiled before the run, so no cap gates it: it publishes in every
        // mode, `--no-jit` included (the image is the program's specialization, not a run-time tier).
        Tier::Ahead => true,
        // No run compiles a base tier where the build has no compiler (see `BASE_AVAILABLE`); the
        // interpreter gives the exact results the gate compares.
        Tier::Base => BASE_AVAILABLE && cap.allows(Depth::Stencil),
    }
}

/// Whether `cap` allows any of `tiers`.
#[inline]
pub fn allows_any(cap: DepthCap, tiers: &[Tier]) -> bool {
    tiers.iter().any(|&tier| allows(cap, tier))
}

/// The execution mode the runtime is set to under `cap`: compiled where BaseJIT may run.
pub fn execution_mode(cap: DepthCap) -> ExecutionMode {
    if allows_any(cap, Tier::ANY) {
        ExecutionMode::Compiled
    } else {
        ExecutionMode::Interpreted
    }
}

/// Makes `cap` the process's cap and derives the engine mode from the same cap.
pub fn install(cap: DepthCap) -> ExecutionMode {
    set_process(cap);
    execution_mode(cap)
}

/// The process's cap (`set_process`).
pub fn process() -> DepthCap {
    process_cap()
}

/// Makes `cap` the process's cap.
pub fn set_process(cap: DepthCap) {
    PROCESS_DEPTH.store(cap.0 as u8, std::sync::atomic::Ordering::Relaxed);
}

/// The tiers a function's code comes from: BaseJIT (stencil rows), or an AOT image.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tier {
    Base,
    /// An AOT image's body: compiled before the run, so no mode's compile gate applies to it.
    Ahead,
}

impl Tier {
    /// Every tier a run compiles on demand.
    pub const ANY: &'static [Tier] = &[Tier::Base];
}

/// Depths in `Depth` order: the process's cap is stored as its discriminant.
const DEPTHS: [Depth; 4] = [Depth::Zero, Depth::Stencil, Depth::Full, Depth::Closed];

static PROCESS_DEPTH: std::sync::atomic::AtomicU8 =
    std::sync::atomic::AtomicU8::new(DepthCap::DEFAULT.0 as u8);

// The cap a test thread runs under, over the process's: tests share one process, so a test that
// needs `--b-jit` selects it for its own thread only (`with_mode`).
#[cfg(any(test, feature = "test-support"))]
thread_local! {
    static TEST_CAP: std::cell::Cell<Option<DepthCap>> = const { std::cell::Cell::new(None) };
}

/// Runs `body` on this thread under `cap`.
#[cfg(any(test, feature = "test-support"))]
pub fn with_mode<R>(cap: DepthCap, body: impl FnOnce() -> R) -> R {
    let before = TEST_CAP.with(|chosen| chosen.replace(Some(cap)));
    let result = body();
    TEST_CAP.with(|chosen| chosen.set(before));
    result
}

#[inline]
fn process_cap() -> DepthCap {
    #[cfg(any(test, feature = "test-support"))]
    if let Some(cap) = TEST_CAP.with(std::cell::Cell::get) {
        return cap;
    }
    DepthCap(DEPTHS[PROCESS_DEPTH.load(std::sync::atomic::Ordering::Relaxed) as usize])
}

/// Whether the process's cap lets any of `tiers` run: the cap half of the one tier predicate
/// (`tier_policy::tier_may_run` adds the memory policy).
#[inline]
pub fn tiers_allowed(tiers: &[Tier]) -> bool {
    allows_any(process_cap(), tiers)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_flag_selects_its_cap() {
        let base = |flag| from_flag(flag).map(|cap| allows(cap, Tier::Base));
        assert_eq!(base("--no-jit"), Some(false));
        assert_eq!(base("--b-jit"), Some(!cfg!(target_arch = "aarch64")));
        assert_eq!(base("--u-jit"), Some(!cfg!(target_arch = "aarch64")));
        assert_eq!(base("--q-jit"), None);
        assert_eq!(base("--jit"), None);
        assert_eq!(mode_named("default"), Some(DepthCap::DEFAULT));
        assert_eq!(mode_named("jit"), None);
        let mut chosen = None;
        let error = select(&mut chosen, "--zz-jit").unwrap_err();
        assert!(error.starts_with("unknown JIT flag --zz-jit") && chosen.is_none());
        assert_eq!(DepthCap::default(), DepthCap::DEFAULT);
    }
}
