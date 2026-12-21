//! Longest first: a batch of independent jobs runs in descending order of the time each took when it
//! last ran beside this executable (kept in `NAME.times`, one `MS KEY` line per job), new jobs first.
//! On n cores the batch then ends near max(longest job, total / n), instead of waiting on a long job
//! that started last.

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;

/// The times of one kind of job (`laws`, `oracle`), by key.
pub struct Times {
    path: Option<PathBuf>,
    ms: HashMap<String, u64>,
}

impl Times {
    /// The times kept for `name`, none when there are none yet.
    pub fn load(name: &str) -> Times {
        let path = std::env::current_exe().ok().and_then(|exe| Some(exe.parent()?.join(format!("{name}.times"))));
        let ms = path.as_ref().and_then(|p| std::fs::read_to_string(p).ok()).map(|t| parse(&t)).unwrap_or_default();
        Times { path, ms }
    }

    /// The jobs' indices, longest first; a job with no time yet counts as the longest.
    pub fn order(&self, keys: &[String]) -> Vec<usize> {
        let mut order: Vec<usize> = (0..keys.len()).collect();
        order.sort_by_key(|&i| std::cmp::Reverse(self.ms.get(&keys[i]).copied().unwrap_or(u64::MAX)));
        order
    }

    pub fn record(&mut self, key: &str, took: Duration) {
        self.ms.insert(key.to_owned(), u64::try_from(took.as_millis()).unwrap_or(u64::MAX));
    }

    /// Writes the times, over those another process kept meanwhile (its other keys stay).
    pub fn save(&self) {
        let Some(path) = &self.path else { return };
        let mut all = std::fs::read_to_string(path).map(|t| parse(&t)).unwrap_or_default();
        all.extend(self.ms.iter().map(|(k, v)| (k.clone(), *v)));
        let mut lines: Vec<String> = all.iter().map(|(k, v)| format!("{v} {k}")).collect();
        lines.sort();
        let tmp = path.with_extension(format!("times-{}.tmp", std::process::id()));
        if std::fs::write(&tmp, lines.join("\n") + "\n").is_err() || std::fs::rename(&tmp, path).is_err() {
            _ = std::fs::remove_file(&tmp);
        }
    }
}

fn parse(text: &str) -> HashMap<String, u64> {
    text.lines().filter_map(|l| l.split_once(' ')).filter_map(|(ms, k)| Some((k.to_owned(), ms.parse().ok()?))).collect()
}
