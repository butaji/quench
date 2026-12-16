//! The process's two diagnostic settings, each read once.
//!
//! `QUENCH_TRACE` names reports (`Trace`). It is a comma list of names, and a name that takes an
//! argument, such as a path, is written `name=value`: `QUENCH_TRACE=gc,js-jit,jit-dump=/tmp/jit`.
//! Reports never change what a program computes. Development experiments are typed values
//! (`experiments`), not environment switches.

use quench_stack::lazy::{Block, SharedLazy};
use std::convert::Infallible;

/// The names a setting was given, as bits indexed by its enum, with their arguments.
struct Named {
    on: u64,
    values: Vec<Option<String>>,
}

fn parse(variable: &str, names: &[&str]) -> Named {
    let mut named = Named {
        on: 0,
        values: vec![None; names.len()],
    };
    let Some(spec) = std::env::var_os(variable) else {
        return named;
    };
    for entry in spec
        .to_string_lossy()
        .split(',')
        .filter(|entry| !entry.is_empty())
    {
        let (name, value) = entry
            .split_once('=')
            .map_or((entry, None), |(name, value)| (name, Some(value)));
        match names.iter().position(|known| *known == name) {
            Some(index) => {
                named.on |= 1u64 << index;
                named.values[index] = value.map(str::to_owned);
            }
            None => eprintln!(
                "Quench: unknown {variable} name `{name}`; known: {}",
                names.join(",")
            ),
        }
    }
    named
}

macro_rules! setting {
    ($(#[$doc:meta])* $variable:literal, $setting:ident { $($(#[$variant_doc:meta])* $variant:ident = $name:literal,)* }) => {
        $(#[$doc])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum $setting {
            $($(#[$variant_doc])* $variant,)*
        }

        impl $setting {
            const NAMES: &[&str] = &[$($name,)*];

            fn named() -> &'static Named {
                const _: () = assert!($setting::NAMES.len() <= u64::BITS as usize);
                struct Parse;
                impl Block for Parse {
                    type Source = ();
                    type Ready = Named;
                    type Ctx<'c> = ();
                    type Error = Infallible;
                    fn materialize((): &(), (): ()) -> Result<Named, Infallible> {
                        Ok(parse($variable, $setting::NAMES))
                    }
                }
                static NAMED: SharedLazy<Parse> = SharedLazy::new(());
                match NAMED.demand(()) {
                    Ok(named) => named,
                    Err(never) => match *never {},
                }
            }

            /// Whether the setting names this.
            pub fn on(self) -> bool {
                Self::named().on & (1u64 << self as u32) != 0
            }

            /// The argument written after `=` for this name, if any.
            pub fn value(self) -> Option<&'static str> {
                Self::named().values[self as usize].as_deref()
            }
        }
    };
}

setting! {
    /// One diagnostic report, named in `QUENCH_TRACE`.
    "QUENCH_TRACE", Trace {
        /// Every loaded program's finished bytecode, printed at exit; `bytecode=lanes` prints
        /// each function's lane view instead (`Vm::report_lane_plan`): which handler each record runs.
        Bytecode = "bytecode",
        JsJit = "js-jit",
        WasmJit = "wasm-jit",
        JitDump = "jit-dump",
        /// Per-loop residual counts of each compiled hot loop (`quench-bench --residuals`).
        Residuals = "residuals",
        PerfMap = "perf-map",
        /// The Jones census: each stitched b-jit body's and region's exits (`QUENCH_BJIT_EXITS`) and
        /// their split by row kind (`QUENCH_BJIT_EXIT_KINDS`, `compiled/checks_certificate.rs`), and the
        /// AOT image's per-function report (`aot/projection/residual_report.rs`).
        Jones = "jones",
        /// The laws' records (`oracle/laws.rs`): each retirement (`QUENCH_RETIRE`, after its generation bump) and each
        /// install a plan's admission decides (`QUENCH_INSTALL`).
        Laws = "laws",
    }
}

/// Whether a compile records its diagnostics, as a value rather than a flag: `Off` makes every
/// report and timing a no-op, so a compile that receives it never branches on a bool.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Diagnostics {
    Off,
    On,
}

impl Diagnostics {
    /// Whether reports are recorded.
    pub fn is_on(self) -> bool {
        matches!(self, Self::On)
    }

    /// `Some(record())` when recorded, `None` when off (`bool::then`).
    pub fn then<T>(self, record: impl FnOnce() -> T) -> Option<T> {
        self.is_on().then(record)
    }

    /// Writes the line `line` names, when recorded.
    pub fn report(self, line: impl FnOnce() -> String) {
        if self.is_on() {
            eprintln!("{}", line());
        }
    }
}

impl From<bool> for Diagnostics {
    /// The capability a trace channel's on/off state selects, converted where it is read.
    fn from(enabled: bool) -> Self {
        if enabled { Self::On } else { Self::Off }
    }
}
