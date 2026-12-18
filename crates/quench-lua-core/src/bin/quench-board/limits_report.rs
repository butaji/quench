//! Table and JSON output of `--limits`: each metric per engine, and the ratios quench / floor and
//! quench / best peer (the lower of lua5.4 and LuaJIT -joff).

use serde_json::{Map, Value, json};

use super::limits::{ENGINE_NAMES, FLOOR, LUA, LUAJIT, Measured, Metrics, QUENCH};

/// A metric's value for one engine, `None` when the tool did not produce it.
type Pick = fn(&Metrics) -> Option<f64>;

const HUGE: f64 = 100.0;
const COL: usize = 12;
const LABEL_COL: usize = 30;
const RATIO_COL: usize = 10;

/// (JSON key, table label, value): the seven measurements of `--limits`.
const METRICS: [(&str, &str, Pick); 7] = [
    ("startup_ir", "startup instructions (Ir)", |m| m.ir.map(as_f64)),
    ("minflt", "minor faults (touched pages)", |m| m.wall_ms.map(|_| as_f64(m.minflt))),
    ("majflt", "major faults", |m| m.wall_ms.map(|_| as_f64(m.majflt))),
    ("rss_exit_kb", "RSS at exit kB", |m| m.exit_rss_kb.map(as_f64)),
    ("peak_rss_kb", "peak RSS kB", |m| m.wall_ms.map(|_| as_f64(m.peak_rss_kb))),
    ("wall_ms", "wall startup ms (min)", |m| m.wall_ms),
    ("syscalls", "syscalls", |m| m.syscalls.map(as_f64)),
];

fn as_f64(v: u64) -> f64 {
    v as f64
}

/// `quench / base`, when both exist and the base is positive.
fn ratio(quench: Option<f64>, base: Option<f64>) -> Option<f64> {
    match (quench, base) {
        (Some(q), Some(b)) if b > 0.0 => Some(q / b),
        _ => None,
    }
}

/// The least value of `pick` among the peers that produced one.
fn best_peer(m: &Measured, pick: Pick) -> Option<f64> {
    [LUA, LUAJIT].iter().filter_map(|&i| pick(&m.cells[i])).min_by(f64::total_cmp)
}

fn cell(v: Option<f64>) -> String {
    match v {
        None => "-".to_owned(),
        Some(v) if v >= HUGE || v.fract() == 0.0 => format!("{v:.0}"),
        Some(v) => format!("{v:.2}"),
    }
}

fn times(r: Option<f64>) -> String {
    r.map_or_else(|| "-".to_owned(), |r| format!("{r:.1}x"))
}

/// The table for one program: each metric per engine, then quench's ratios.
pub fn print_table(m: &Measured) {
    println!("\n== {}.lua  (quench / floor; quench / best peer = min of lua5.4, luajit -joff)", m.name);
    print!("{:<LABEL_COL$}", "metric");
    for name in ENGINE_NAMES {
        print!("{name:>COL$}");
    }
    println!("{:>RATIO_COL$}{:>RATIO_COL$}", "q/floor", "q/peer");
    for (_, label, pick) in METRICS {
        print!("{label:<LABEL_COL$}");
        for c in &m.cells {
            print!("{:>COL$}", cell(pick(c)));
        }
        let q = pick(&m.cells[QUENCH]);
        let over_floor = times(ratio(q, pick(&m.cells[FLOOR])));
        let over_peer = times(ratio(q, best_peer(m, pick)));
        println!("{over_floor:>RATIO_COL$}{over_peer:>RATIO_COL$}");
    }
    for (i, c) in m.cells.iter().enumerate() {
        for note in &c.notes {
            println!("  note {}: {note}", ENGINE_NAMES[i]);
        }
    }
    println!("  RSS at exit: quench reads VmRSS on its QUENCH_TRACE=limits line; peers report the wait4 peak.");
}

fn metrics_json(c: &Metrics) -> Value {
    let mut o: Map<String, Value> = METRICS.iter().map(|(k, _, pick)| ((*k).to_owned(), json!(pick(c)))).collect();
    o.insert("notes".to_owned(), json!(c.notes));
    Value::Object(o)
}

fn ratios_json(q: &Measured, base: impl Fn(&Measured, Pick) -> Option<f64>) -> Value {
    let o: Map<String, Value> = METRICS
        .iter()
        .map(|(k, _, pick)| ((*k).to_owned(), json!(ratio(pick(&q.cells[QUENCH]), base(q, *pick)))))
        .collect();
    Value::Object(o)
}

/// The whole `--limits` result as JSON, for tracking per core block.
pub fn json_report(label: &str, floor: &str, runs: usize, programs: &[Measured]) -> Value {
    let program = |m: &Measured| {
        let engines: Map<String, Value> = ENGINE_NAMES.iter().zip(&m.cells).map(|(n, c)| ((*n).to_owned(), metrics_json(c))).collect();
        json!({
            "engines": engines,
            "over_floor": ratios_json(m, |m, pick| pick(&m.cells[FLOOR])),
            "over_best_peer": ratios_json(m, best_peer),
        })
    };
    let programs: Map<String, Value> = programs.iter().map(|m| (m.name.to_owned(), program(m))).collect();
    json!({ "label": label, "floor": floor, "runs": runs, "rss_exit_source": { "quench": "proc_status", "peers": "wait4_peak" }, "programs": programs })
}
