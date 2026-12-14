//! The JIT modes a process can run in, and the tiers each one enables: the one place the flags
//! `--no-jit`, `--b-jit` and `--u-jit` are defined. The run-time tier is BaseJIT, the interpreter
//! partially evaluated on bytecode (stencil rows); UltraJIT is the residual program, the staged
//! rows projected over the closed program's facts (`quench::aot::projection`), which runs before any
//! engine starts. No tier lowers bytecode by hand: there is no other Cranelift tier.
use crate::ExecutionMode;

/// The build controls whether a run-time compiler exists. On AArch64 a stitched
/// region entered mid-loop still starts its induction at zero (TOD-1202).
/// Ahead images may use their prebuilt bodies independently of this capability.
pub(crate) const BASE_AVAILABLE: bool = cfg!(all(feature = "jit", not(target_arch = "aarch64")));

/// Which tiers run: the interpreter alone, BaseJIT (stencils) alone, or the residual program over
/// BaseJIT (`--u-jit` and the default).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum JitMode {
    /// `--no-jit`: the interpreter alone.
    Interp,
    /// `--b-jit`: BaseJIT (stencils) alone.
    BaseOnly,
    /// `--u-jit`: the residual program where the analysis keeps the script, BaseJIT otherwise.
    UltraOnly,
    /// No flag: project eligible scripts, falling back to the BaseJIT engine.
    #[default]
    Full,
}

impl JitMode {
    /// Every mode a flag selects, with its flag: the one table `from_flag`, `flag` and `name` read.
    pub const FLAGGED: [(Self, &'static str); 3] = [
        (Self::Interp, "--no-jit"),
        (Self::BaseOnly, "--b-jit"),
        (Self::UltraOnly, "--u-jit"),
    ];

    /// The mode a command line flag selects, or `None` if the flag is not a JIT mode.
    pub fn from_flag(flag: &str) -> Option<Self> {
        Self::FLAGGED
            .iter()
            .find(|(_, own)| *own == flag)
            .map(|(mode, _)| *mode)
    }

    /// The flag that selects this mode; none for the default.
    pub fn flag(self) -> Option<&'static str> {
        Self::FLAGGED
            .iter()
            .find(|(mode, _)| *mode == self)
            .map(|(_, flag)| *flag)
    }

    /// The name reports give this mode: its flag without the dashes, `jit` for the default.
    pub fn name(self) -> &'static str {
        self.flag()
            .map_or("jit", |flag| flag.trim_start_matches("--"))
    }

    /// The mode the process runs in (`set_process_mode`).
    pub fn process() -> Self {
        process_mode()
    }

    /// Whether `arg` has the shape of a JIT mode flag (`--no-jit`, `--b-jit`, the removed `--jit`, or an unknown `--x-jit`).
    pub fn is_flag(arg: &str) -> bool {
        arg.starts_with("--") && arg.ends_with("-jit")
    }

    /// Record `flag` as the process's mode in `chosen`: an error message if a mode was already
    /// chosen or the flag is the removed `--jit`.
    pub fn select(chosen: &mut Option<Self>, flag: &str) -> Result<(), String> {
        match (chosen.is_some(), Self::from_flag(flag)) {
            (true, _) => Err("only one of --no-jit, --b-jit and --u-jit can be used".into()),
            (false, Some(mode)) => {
                let _: () = *chosen = Some(mode);
                Ok(())
            }
            (false, None) if flag == "--jit" => Err(
                "--jit was removed: JIT is the default, and --no-jit selects the interpreter"
                    .into(),
            ),
            (false, None) => Err(format!(
                "unknown JIT flag {flag}: use --no-jit, --b-jit or --u-jit"
            )),
        }
    }

    /// Whether `tier` may run in this mode: the one table every tier question reads.
    pub fn allows(self, tier: Tier) -> bool {
        match tier {
            Tier::Ahead => true,
            Tier::Base => BASE_AVAILABLE && self != Self::Interp,
        }
    }

    /// Whether any of `tiers` may run in this mode.
    #[inline]
    pub fn allows_any(self, tiers: &[Tier]) -> bool {
        tiers.iter().any(|&tier| self.allows(tier))
    }

    /// The execution mode the runtime is set to: compiled where BaseJIT may run.
    pub fn execution_mode(self) -> ExecutionMode {
        if self.allows_any(Tier::ANY) {
            ExecutionMode::Compiled
        } else {
            ExecutionMode::Interpreted
        }
    }

    /// Install the process tier policy and derive the engine mode from the same selection.
    pub fn install_process_mode(self) -> ExecutionMode {
        self.set_process_mode();
        self.execution_mode()
    }

    /// Makes this the process's mode.
    pub fn set_process_mode(self) {
        PROCESS_MODE.store(self as u8, std::sync::atomic::Ordering::Relaxed);
    }
}

/// The tiers a function's code comes from: BaseJIT (stencil rows), or an AOT image.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tier {
    Base,
    /// An AOT image's body: compiled before the run, so no mode's compile gate applies to it, and it publishes in
    /// every mode, `--no-jit` included (the image is the program's specialization, not a run-time tier).
    Ahead,
}

impl Tier {
    /// Every tier.
    pub const ANY: &'static [Tier] = &[Tier::Base];
}

static PROCESS_MODE: std::sync::atomic::AtomicU8 =
    std::sync::atomic::AtomicU8::new(JitMode::Full as u8);

// The mode a test thread runs in, over the process's: tests share one process, so a test that
// needs `--b-jit` selects it for its own thread only (`with_mode`).
#[cfg(any(test, feature = "test-support"))]
thread_local! {
    static TEST_MODE: std::cell::Cell<Option<JitMode>> = const { std::cell::Cell::new(None) };
}

/// Runs `body` on this thread in `mode`.
#[cfg(any(test, feature = "test-support"))]
pub fn with_mode<R>(mode: JitMode, body: impl FnOnce() -> R) -> R {
    let before = TEST_MODE.with(|chosen| chosen.replace(Some(mode)));
    let result = body();
    TEST_MODE.with(|chosen| chosen.set(before));
    result
}

#[inline]
fn process_mode() -> JitMode {
    #[cfg(any(test, feature = "test-support"))]
    if let Some(mode) = TEST_MODE.with(std::cell::Cell::get) {
        return mode;
    }
    match PROCESS_MODE.load(std::sync::atomic::Ordering::Relaxed) {
        mode if mode == JitMode::Interp as u8 => JitMode::Interp,
        mode if mode == JitMode::BaseOnly as u8 => JitMode::BaseOnly,
        mode if mode == JitMode::UltraOnly as u8 => JitMode::UltraOnly,
        mode if mode == JitMode::Full as u8 => JitMode::Full,
        _ => JitMode::default(),
    }
}

/// Whether the process's mode lets any of `tiers` run: the mode half of the one tier predicate
/// (`tier_policy::tier_may_run` adds the memory policy).
#[inline]
pub fn tiers_allowed(tiers: &[Tier]) -> bool {
    // With no compiler the process setting cannot affect any tier.
    let mode = if BASE_AVAILABLE {
        process_mode()
    } else {
        JitMode::Interp
    };
    mode.allows_any(tiers)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_flag_selects_its_tiers() {
        let base = |flag| JitMode::from_flag(flag).map(|mode| mode.allows(Tier::Base));
        assert_eq!(base("--no-jit"), Some(false));
        assert_eq!(base("--b-jit"), Some(BASE_AVAILABLE));
        assert_eq!(base("--u-jit"), Some(BASE_AVAILABLE));
        assert_eq!(base("--q-jit"), None);
        assert_eq!(base("--jit"), None);
        let mut chosen = None;
        let error = JitMode::select(&mut chosen, "--zz-jit").unwrap_err();
        assert!(error.starts_with("unknown JIT flag --zz-jit") && chosen.is_none());
        assert_eq!(JitMode::default().allows(Tier::Base), BASE_AVAILABLE);
    }

    #[test]
    fn process_policy_cannot_create_a_missing_compiler() {
        let available = cfg!(all(feature = "jit", not(target_arch = "aarch64")));
        assert_eq!(ExecutionMode::Compiled.compiles(), available);
        for mode in [
            JitMode::Interp,
            JitMode::BaseOnly,
            JitMode::UltraOnly,
            JitMode::Full,
        ] {
            with_mode(mode, || {
                let compile = available && mode != JitMode::Interp;
                assert_eq!(tiers_allowed(Tier::ANY), compile);
                assert_eq!(mode.execution_mode() == ExecutionMode::Compiled, compile);
                assert!(tiers_allowed(&[Tier::Ahead]));
                assert!(!tiers_allowed(&[]));
            });
        }
    }
}
