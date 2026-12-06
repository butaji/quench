//! Running one program in every engine configuration and comparing what each printed.
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// One way to run a program: a label, an executable and the arguments before the script.
pub struct Mode {
    pub label: String,
    pub program: PathBuf,
    pub arguments: Vec<String>,
}

/// What a run printed and how it ended; `None` where it ran past the time limit, which proves nothing.
#[derive(PartialEq, Eq, Clone, Debug)]
pub struct Outcome {
    pub stdout: String,
    pub status: Option<i32>,
}

/// How often a running child is polled for its exit.
const POLL: Duration = Duration::from_millis(5);

pub fn run(mode: &Mode, script: &Path, limit: Duration) -> Option<Outcome> {
    let mut child = Command::new(&mode.program)
        .args(&mode.arguments)
        .arg(script)
        .env_remove("NODE_OPTIONS")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut pipe = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut text = String::new();
        pipe.read_to_string(&mut text)
            .map(|_| text)
            .unwrap_or_default()
    });
    let started = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().ok()? {
            break status;
        }
        if started.elapsed() > limit {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
        std::thread::sleep(POLL);
    };
    Some(Outcome {
        stdout: reader.join().ok()?,
        status: status.code(),
    })
}

/// The modes whose outcome differs from the first mode's, or `None` where a mode timed out.
pub fn disagreeing(modes: &[Mode], script: &Path, limit: Duration) -> Option<Vec<usize>> {
    let outcomes: Vec<Outcome> = modes
        .iter()
        .map(|mode| run(mode, script, limit))
        .collect::<Option<_>>()?;
    Some(
        (1..outcomes.len())
            .filter(|&index| outcomes[index] != outcomes[0])
            .collect(),
    )
}

/// The first line on which two outputs differ, for the report.
pub fn first_difference(left: &str, right: &str) -> String {
    let mut lines = left.lines().zip(right.lines());
    match lines.position(|(a, b)| a != b) {
        Some(at) => format!(
            "line {}: {:?} vs {:?}",
            at + 1,
            left.lines().nth(at).unwrap_or(""),
            right.lines().nth(at).unwrap_or("")
        ),
        None => format!(
            "lengths {} vs {} lines",
            left.lines().count(),
            right.lines().count()
        ),
    }
}
