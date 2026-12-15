//! The development experiments a run is started with: typed values that the command line or an
//! embedder chooses once, before the engine starts. Nothing reads the environment for them.
//!
//! Each field's default is the measured configuration. The first `choose` fixes the process's
//! experiments; a read before any choice fixes the defaults.

use std::sync::OnceLock;

use crate::clock::Clock;

/// Where a requested compile runs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CompileSchedule {
    /// On the code generator's thread; the requester polls for the result.
    #[default]
    Background,
    /// On the requesting thread, installed at once, so a measurement sees the code a run installs.
    Inline,
}

/// Which Wasm functions compile, for A/B runs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WasmTiering {
    /// Hot roots only; the whole module never compiles.
    pub selective: bool,
    /// A bounded root compilation of the residual Wasm function with this index.
    pub root: Option<usize>,
    /// Only the selected root compiles; hot callees stay interpreted.
    pub root_only: bool,
    /// Tiering starts at the selected root and promotes hot fallback callees.
    pub root_first: bool,
}

/// Every experiment a run can choose.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Experiments {
    /// Where requested compiles run.
    pub compile: CompileSchedule,
    /// Whether the JavaScript-visible clocks are virtual and deterministic.
    pub clock: Clock,
    /// Whether `process.__irMark` exists and each compile is bracketed by a profiling mark.
    pub ir_mark: bool,
    /// The Wasm compile selection.
    pub wasm: WasmTiering,
}

static CHOSEN: OnceLock<Experiments> = OnceLock::new();

/// The command-line flags that set an experiment.
const FLAGS: [&str; 7] = [
    "--compile",
    "--virtual-clock",
    "--ir-mark",
    "--wasm-selective",
    "--wasm-root",
    "--wasm-root-only",
    "--wasm-root-first",
];

impl Experiments {
    /// Applies the command-line flag `flag` (`--compile=inline`, `--ir-mark`, ...). `None` when the
    /// flag is not an experiment; otherwise whether its value is valid.
    pub fn apply_flag(&mut self, flag: &str) -> Option<Result<(), String>> {
        let (name, value) = flag
            .split_once('=')
            .map_or((flag, None), |(name, value)| (name, Some(value)));
        if !FLAGS.contains(&name) {
            return None;
        }
        let applied = match (name, value) {
            ("--compile", Some("inline")) => {
                self.compile = CompileSchedule::Inline;
                Ok(())
            }
            ("--compile", Some("background")) => {
                self.compile = CompileSchedule::Background;
                Ok(())
            }
            ("--virtual-clock", None) => {
                self.clock = Clock::Virtual;
                Ok(())
            }
            ("--ir-mark", None) => {
                self.ir_mark = true;
                Ok(())
            }
            _ => self
                .apply_wasm_flag(name, value)
                .unwrap_or_else(|| Err(format!("{flag} is not a valid use of {name}"))),
        };
        Some(applied)
    }

    /// Applies a WebAssembly experiment flag: `None` when `name` is not one of them.
    fn apply_wasm_flag(&mut self, name: &str, value: Option<&str>) -> Option<Result<(), String>> {
        let applied = match (name, value) {
            ("--wasm-selective", None) => {
                self.wasm.selective = true;
                Ok(())
            }
            ("--wasm-root-only", None) => {
                self.wasm.root_only = true;
                Ok(())
            }
            ("--wasm-root-first", None) => {
                self.wasm.root_first = true;
                Ok(())
            }
            ("--wasm-root", Some(index)) => index
                .parse()
                .map(|index| self.wasm.root = Some(index))
                .map_err(|_| format!("--wasm-root needs a function index, not `{index}`")),
            _ => return None,
        };
        Some(applied)
    }
}

/// Fixes the process's experiments. Returns the rejected value when one was already fixed or read.
pub fn choose(experiments: Experiments) -> Result<(), Experiments> {
    CHOSEN.set(experiments)
}

/// The process's experiments: the chosen ones, else the defaults.
pub fn get() -> &'static Experiments {
    CHOSEN.get_or_init(Experiments::default)
}
