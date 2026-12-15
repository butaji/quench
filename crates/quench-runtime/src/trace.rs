//! The process's two diagnostic settings, each read once.
//!
//! `QUENCH_TRACE` names reports (`Channel`); `QUENCH_DEV` names temporary development
//! experiments (`Dev`). Each is a comma list of names, and a name that takes an argument,
//! such as a path, is written `name=value`: `QUENCH_TRACE=gc,js-jit,jit-dump=/tmp/jit`.
//! Reports never change what a program computes; experiments are off in every measured
//! configuration, and each one is deleted once it is either adopted or rejected.

use std::sync::OnceLock;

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
                static NAMED: OnceLock<Named> = OnceLock::new();
                NAMED.get_or_init(|| parse($variable, Self::NAMES))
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
    "QUENCH_TRACE", Channel {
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

setting! {
    /// One temporary development experiment, named in `QUENCH_DEV`; none is on by default.
    "QUENCH_DEV", Dev {
        /// The memory-first heap policy in place of the default.
        MemoryFirst = "memory-first",
        /// A requested compile runs on the requesting thread and installs at once, as in tests:
        /// instruction counts then see the code a run installs.
        SyncCompile = "sync-compile",
        /// Selective Wasm hot-root tiering (`wasm-selective`).
        WasmSelective = "wasm-selective",
        /// A bounded root compilation of the residual Wasm function `wasm-root=N`.
        WasmRoot = "wasm-root",
        /// Only the selected root compiles; hot callees stay interpreted.
        WasmRootOnly = "wasm-root-only",
        /// Tiering starts at the selected root and promotes hot fallback callees.
        WasmRootFirst = "wasm-root-first",
        /// JavaScript-visible clocks and `Math.random` are deterministic (`crate::clock`):
        /// instruction counts stop depending on host speed. Printed scores are then meaningless.
        VirtualClock = "virtual-clock",
        /// `process.__irMark()` exists and calls `quench_ir_mark`, where callgrind splits its
        /// counts (`--dump-before=quench_ir_mark`): the per-primitive instruction budget
        /// (`quench-gate`'s `ir-budget` step) measures each primitive between two marks.
        IrMark = "ir-mark",
        /// `force-guard=N`: in a `tier-stress` build, the Nth guard each thread's compiles emit
        /// always leaves (`compiled::forced_miss`): the differential's forced-deopt legs.
        ForceGuard = "force-guard",
    }
}

/// Profiling boundary around each compile (`QUENCH_DEV=ir-mark`): it does nothing, and callgrind
/// started with `--dump-before=quench_compile_mark` (with `--separate-threads=yes` for the code
/// generator's thread) writes the counts since the previous mark. A compile's begin and end both
/// call it, so the dump between a pair is that compile's cost; each call prints its tag first
/// (`QUENCH_COMPILE_MARK`, in dump order per thread), naming the tier, the unit's kind and site.
#[unsafe(no_mangle)]
#[inline(never)]
pub extern "C" fn quench_compile_mark() {
    std::hint::black_box(());
}

/// One compile bracketed by `quench_compile_mark` (`QUENCH_DEV=ir-mark`): begins where it is made,
/// ends where it drops. Without the setting it holds nothing and marks nothing.
#[must_use = "the mark ends where it drops"]
pub struct CompileMark(Option<(&'static str, &'static str, u32, u32, usize)>);

impl CompileMark {
    /// Begins the mark of a `tier` (`b-jit`, `u-jit`) compile of a `kind` (`region`, `body`,
    /// `plan`) unit of `function` at `pc` (a loop header, or 0 for a whole body), `bytecodes` long
    /// (asked only under the setting), so a compile's cost fits against its size.
    pub fn begin(
        tier: &'static str,
        kind: &'static str,
        function: u32,
        pc: u32,
        bytecodes: impl FnOnce() -> usize,
    ) -> Self {
        if !Dev::IrMark.on() {
            return Self(None);
        }
        let tag = (tier, kind, function, pc, bytecodes());
        print_compile_mark("begin", tag);
        quench_compile_mark();
        Self(Some(tag))
    }
}

impl Drop for CompileMark {
    fn drop(&mut self) {
        if let Some(tag) = self.0 {
            quench_compile_mark();
            print_compile_mark("end", tag);
        }
    }
}

fn print_compile_mark(
    edge: &str,
    (tier, kind, function, pc, bytecodes): (&str, &str, u32, u32, usize),
) {
    eprintln!(
        "QUENCH_COMPILE_MARK {{\"edge\":\"{edge}\",\"tier\":\"{tier}\",\"kind\":\"{kind}\",\"function\":{function},\"pc\":{pc},\"bytecodes\":{bytecodes},\"thread\":\"{:?}\"}}",
        std::thread::current().id()
    );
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
