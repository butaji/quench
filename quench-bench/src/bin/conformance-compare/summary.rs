//! Aggregates the measured samples per engine and per area into the summary JSON: totals,
//! medians across rounds, and each engine's ratios to Quench against the win margin.

use super::*;
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::process::Command;
use std::thread;
use std::time::Duration;

use serde_json::{json, Value};

const KIB: f64 = 1024.0;
/// The median of `n` sorted values is the element at index `n / MEDIAN_DIVISOR`.
const MEDIAN_DIVISOR: usize = 2;

#[derive(Default, Clone)]
struct Totals {
    cases: usize,
    passed: usize,
    timeouts: usize,
    wall_ms: f64,
    cpu_ms: f64,
    rss: Vec<i64>,
}

impl Totals {
    fn add(&mut self, sample: &Sample) {
        self.cases += 1;
        self.passed += usize::from(sample.passed);
        self.timeouts += usize::from(sample.status == TIMEOUT_STATUS);
        self.wall_ms += sample.wall_ms;
        self.cpu_ms += sample.user_ms + sample.sys_ms;
        self.rss.push(sample.maxrss_kib);
    }

    fn json(&self) -> Value {
        let mut rss = self.rss.clone();
        rss.sort_unstable();
        let percentile = |fraction: f64| {
            rss.get(((rss.len() as f64 - 1.0) * fraction).round() as usize)
                .copied()
                .unwrap_or(0)
        };
        json!({
            "cases": self.cases, "passed": self.passed, "timeouts": self.timeouts,
            "wall_s": self.wall_ms / MICROS_PER_MILLI, "cpu_s": self.cpu_ms / MICROS_PER_MILLI,
            "rss_median_mib": percentile(0.5) as f64 / KIB, "rss_p95_mib": percentile(0.95) as f64 / KIB,
            "rss_max_mib": percentile(1.0) as f64 / KIB,
            "rss_mean_mib": rss.iter().sum::<i64>() as f64 / rss.len().max(1) as f64 / KIB,
        })
    }
}

/// The metrics compared per area, each lower-is-better.
pub(super) const METRICS: [&str; 4] = ["cpu_s", "wall_s", "rss_median_mib", "rss_max_mib"];

/// Each (case, engine)'s rounds as one sample: the median wall time, CPU time (as
/// `user_ms`) and peak RSS, passing only when every round passed. `samples` is sorted by
/// case, engine and round.
fn medians(samples: &[Sample]) -> Vec<Sample> {
    fn median(mut values: Vec<f64>) -> f64 {
        values.sort_by(f64::total_cmp);
        values[values.len() / MEDIAN_DIVISOR]
    }
    samples
        .chunk_by(|left, right| (left.case, left.engine) == (right.case, right.engine))
        .map(|rounds| Sample {
            wall_ms: median(rounds.iter().map(|sample| sample.wall_ms).collect()),
            user_ms: median(
                rounds
                    .iter()
                    .map(|sample| sample.user_ms + sample.sys_ms)
                    .collect(),
            ),
            sys_ms: 0.0,
            maxrss_kib: median(
                rounds
                    .iter()
                    .map(|sample| sample.maxrss_kib as f64)
                    .collect(),
            ) as i64,
            status: rounds
                .iter()
                .map(|sample| sample.status)
                .find(|status| *status != 0)
                .unwrap_or(0),
            passed: rounds.iter().all(|sample| sample.passed),
            ..rounds[0].clone()
        })
        .collect()
}

/// One group's totals as JSON: each engine's values, the quench ratio of each metric against the
/// other engines, and the metrics where a ratio misses the win margin.
fn compare_totals(totals: &[Totals]) -> Value {
    let values = totals.iter().map(Totals::json).collect::<Vec<_>>();
    let mut ratios = serde_json::Map::new();
    let mut losses = Vec::new();
    for metric in METRICS {
        let quench = values[0][metric].as_f64().unwrap_or(0.0);
        for (engine, other) in values.iter().enumerate().skip(1) {
            let other = other[metric].as_f64().unwrap_or(0.0);
            let ratio = if other > 0.0 {
                quench / other
            } else {
                f64::INFINITY
            };
            ratios.insert(format!("{metric}/{}", ENGINES[engine]), json!(ratio));
            if ratio > 1.0 - WIN_MARGIN {
                losses.push(format!("{metric} vs {} {:.2}x", ENGINES[engine], ratio));
            }
        }
    }
    json!({
        "engines": ENGINES.iter().zip(&values).map(|(name, value)| (name.to_string(), value.clone()))
            .collect::<serde_json::Map<_, _>>(),
        "quench_ratio": ratios,
        "below_margin": losses,
    })
}

pub(super) fn summarize(
    options: &Options,
    cases: &[Case],
    samples: &[Sample],
    excluded: usize,
    elapsed: Duration,
) -> Value {
    let samples = medians(samples);
    let mut overall = vec![Totals::default(); ENGINES.len()];
    let mut areas = BTreeMap::<&str, Vec<Totals>>::new();
    for sample in &samples {
        overall[sample.engine].add(sample);
        areas
            .entry(&cases[sample.case].area)
            .or_insert_with(|| vec![Totals::default(); ENGINES.len()])[sample.engine]
            .add(sample);
    }
    json!({
        "suite": match options.suite { Suite::Test262 => "test262", Suite::Wasm => "wasm" },
        "mode": options.mode.name(),
        "jobs": options.jobs,
        "timeout_ms": options.timeout.as_millis(),
        "every": options.every,
        "rounds": options.rounds,
        "elapsed_s": elapsed.as_secs_f64(),
        "excluded_cases": excluded,
        "host": host_json(),
        "versions": {
            "quench": git_head(), "quench_binary": options.quench,
            "node": version(&options.node), "bun": version(&options.bun),
        },
        "win_margin": WIN_MARGIN,
        "overall": compare_totals(&overall),
        "areas": areas.iter().map(|(area, totals)| (area.to_string(), compare_totals(totals))).collect::<serde_json::Map<_, _>>(),
    })
}

/// The measuring machine: its CPU count, CPU model and the first line of `/proc/meminfo`.
fn host_json() -> Value {
    json!({
        "cpus": thread::available_parallelism().map_or(0, |jobs| jobs.get()),
        "cpu_model": fs::read_to_string("/proc/cpuinfo").ok().and_then(|info| info.lines()
            .find(|line| line.starts_with("model name")).map(|line| line.split(':').nth(1).unwrap_or("").trim().to_owned())),
        "memory": fs::read_to_string("/proc/meminfo").ok().and_then(|info| info.lines().next().map(str::to_owned)),
    })
}

fn version(binary: &Path) -> String {
    Command::new(binary)
        .arg("--version")
        .env_remove("BUN_OPTIONS")
        .output()
        .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned())
        .unwrap_or_default()
}

fn git_head() -> String {
    Command::new("git")
        .args(["rev-parse", "HEAD"])
        .output()
        .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned())
        .unwrap_or_default()
}
