//! Step: the interpreter's instruction count on the kernel fixtures may not grow. Each C-parity
//! kernel runs under `--no-jit` in callgrind, cold (no compile cache, no startup snapshot), and
//! its total Ir is held to `crates/quench-tier-corpus/no_jit_ir.txt`: growth past the tolerance
//! fails, a drop past it lowers the ceiling, and `--record` writes a kernel without one. A JIT
//! change that costs the interpreter (an out-of-line accessor, a per-read branch) shows here
//! before it lands (TOD-1764).

use std::{fs, path::Path};

use crate::tier_order::SAME_COUNT_DIVISOR;
use crate::{
    build::NODE,
    config::Config,
    cparity,
    ir::Ir,
    ir_budget::callgrind::total_of,
    ledger::{Ledger, LedgerMode, LedgerRow},
    process,
    step::Verdict,
    tiers::INTERPRETER,
};

const RATCHET: &str = "crates/quench-tier-corpus/no_jit_ir.txt";
const CALLGRIND: [&str; 2] = ["--tool=callgrind", "--callgrind-out-file=/dev/null"];
/// Cold runs: no on-disk compile cache, no startup snapshot.
const COLD: [(&str, &str); 2] = [
    ("QUENCH_COMPILE_CACHE", ""),
    ("QUENCH_STARTUP_SNAPSHOT", "off"),
];

/// The total Ir of `kernel` run by the interpreter.
fn instructions(config: &Config, host: &Path, kernel: &Path) -> Result<Ir, String> {
    let mut command = config.command(process::VALGRIND);
    command
        .args(CALLGRIND)
        .arg(host)
        .arg(INTERPRETER)
        .arg(kernel)
        .envs(COLD);
    let run = process::run(&mut command)?;
    total_of(&run.stderr).ok_or_else(|| {
        format!(
            "{}: callgrind reported no total\n{}",
            kernel.display(),
            run.excerpt()
        )
    })
}

/// A kernel's ceiling: the interpreter's Ir it may not grow past.
impl LedgerRow for Ir {
    fn parse_fields(fields: &[&str]) -> Result<Self, String> {
        let [count] = fields else {
            return Err("expected one count".to_owned());
        };
        count
            .parse()
            .map_err(|_| format!("`{count}` is not a count"))
    }

    fn render_fields(&self) -> String {
        self.to_string()
    }
}

/// A kernel's name: its file stem.
fn kernel_name(kernel: &Path) -> String {
    kernel
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or_default()
        .to_owned()
}

/// How one kernel's count stands against its recorded ceiling.
enum Standing {
    Within,
    Lowered,
    Grown(String),
}

/// Judges `count` of kernel `name` against its ceiling; a lowered or newly recorded ceiling is
/// written into `ceilings`.
fn judge(ceilings: &mut Ledger<Ir>, name: String, count: Ir, record: bool) -> Standing {
    let slack = |ceiling: Ir| ceiling.0 / SAME_COUNT_DIVISOR;
    match ceilings.rows.get(&name).copied() {
        Some(ceiling) if count.0 > ceiling.0 + slack(ceiling) => {
            Standing::Grown(format!("{name}: {count} Ir, ceiling {ceiling}"))
        }
        Some(ceiling) if count.0 + slack(ceiling) < ceiling.0 => {
            ceilings.rows.insert(name, count);
            Standing::Lowered
        }
        Some(_) => Standing::Within,
        None if record => {
            ceilings.rows.insert(name, count);
            Standing::Within
        }
        None => Standing::Grown(format!(
            "{name}: {count} Ir, no ceiling recorded (--record)"
        )),
    }
}

pub fn run(config: &Config) -> Verdict {
    let host = config.binary(NODE)?;
    let path = config.root.join(RATCHET);
    let before = fs::read_to_string(&path).unwrap_or_default();
    let mut ceilings: Ledger<Ir> = Ledger::parse(&before)?;
    let kernels = cparity::kernels(&config.root.join(cparity::KERNELS))
        .map_err(|error| format!("{}: {error}", cparity::KERNELS))?;
    let (mut grown, mut lowered) = (Vec::new(), 0);
    let record = config.ledger == LedgerMode::Record;
    for kernel in &kernels {
        let name = kernel_name(kernel);
        let count = instructions(config, &host, kernel)?;
        match judge(&mut ceilings, name, count, record) {
            Standing::Within => {}
            Standing::Lowered => lowered += 1,
            Standing::Grown(message) => grown.push(message),
        }
    }
    let after = ceilings.render();
    if after != before {
        fs::write(&path, &after).map_err(|error| format!("{}: {error}", path.display()))?;
    }
    if grown.is_empty() {
        Ok(format!(
            "{} kernels within their no-JIT Ir ceilings; {lowered} lowered",
            kernels.len()
        ))
    } else {
        Err(grown.join("\n"))
    }
}
