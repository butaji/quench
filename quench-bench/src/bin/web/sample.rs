//! Starts one framework server, waits for it, verifies it and measures each workload.

use super::*;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    net::TcpStream,
    path::Path,
    process::Command,
    thread,
    time::Instant,
};

/// Milliseconds in one second, to report wall time in milliseconds.
const MILLIS_PER_SECOND: f64 = 1e3;

/// The workloads measured after verification: name, route and open connections.
const WORKLOADS: [(&str, &str, &str); 4] = [
    ("ping", "/", "500"),
    ("query", "/id/1?name=bun", "500"),
    ("body", "/json", "500"),
    ("video", "/video", "10"),
];

pub(super) fn sample(
    suite: &Path,
    dir: &Path,
    binary: &str,
    runtime: &str,
    mode: Mode,
    entry: &Path,
    load: &str,
    seconds: u64,
) -> Result<Value> {
    let (server, start) = start_server(suite, dir, binary, runtime, mode, entry)?;
    let startup_ms = start.elapsed().as_secs_f64() * MILLIS_PER_SECOND;
    let memory_before = proc_status(&server);
    let checks = validate(suite, dir);
    let mut samples = Vec::new();
    for (name, path, connections) in WORKLOADS {
        let sample = match failed_check(&checks, name) {
            Some(error) => json!({"workload":name,"valid":false,"error":error}),
            None if seconds == 0 => json!({"workload":name,"valid":true,"verification_only":true}),
            None => measure_workload(suite, dir, load, seconds, name, path, connections)?,
        };
        samples.push(sample);
    }
    let memory_after = proc_status(&server);
    let valid = samples.iter().all(|s| s["valid"] == true);
    Ok(
        json!({"valid":valid,"startup_ms":startup_ms,"correctness":checks,"workloads":samples,"linux_proc_status_before":memory_before,"linux_proc_status_after":memory_after}),
    )
}

/// Spawns `entry` under `binary` in `mode` and returns once the suite port accepts connections,
/// with the instant the start began.
fn start_server(
    suite: &Path,
    dir: &Path,
    binary: &str,
    runtime: &str,
    mode: Mode,
    entry: &Path,
) -> Result<(Server, Instant)> {
    if TcpStream::connect("127.0.0.1:3000").is_ok() {
        return Err("port 3000 already occupied; refusing to kill another process".into());
    }
    fs::create_dir(dir)?;
    let mut cmd = Command::new(binary);
    cmd.args(mode.server_args(runtime))
        .envs(mode.server_env(runtime).iter().copied());
    let start = Instant::now();
    let mut server = Server(
        cmd.arg(entry)
            .current_dir(suite)
            .env_remove("NODE_OPTIONS")
            .env_remove("BUN_OPTIONS")
            .stdout(File::create(dir.join("server.stdout"))?)
            .stderr(File::create(dir.join("server.stderr"))?)
            .spawn()?,
    );
    while TcpStream::connect("127.0.0.1:3000").is_err() {
        if let Some(status) = server.0.try_wait()? {
            return Err(format!("server exited {status}; see server.stderr").into());
        }
        if start.elapsed() > STARTUP_TIMEOUT {
            return Err("server startup timed out".into());
        }
        thread::sleep(POLL);
    }
    Ok((server, start))
}

/// The server's Linux `/proc` status snapshot, if the process still has one.
fn proc_status(server: &Server) -> Option<String> {
    fs::read_to_string(format!("/proc/{}/status", server.0.id())).ok()
}

/// The error of the failed correctness check that gates workload `name`, if any.
fn failed_check<'a>(checks: &'a BTreeMap<String, String>, name: &str) -> Option<&'a String> {
    checks
        .iter()
        .find(|(key, value)| {
            (key.as_str() == name || (name == "query" && key.as_str() == "query-dynamic"))
                && value.as_str() != "passed"
        })
        .map(|(_, error)| error)
}

/// Runs the load generator on workload `name`, keeps its raw output and judges it.
fn measure_workload(
    suite: &Path,
    dir: &Path,
    load: &str,
    seconds: u64,
    name: &str,
    path: &str,
    connections: &str,
) -> Result<Value> {
    let url = format!("{URL}{path}");
    let duration = format!("{seconds}s");
    let mut args = load_args(name, connections, &duration);
    args.push(&url);
    let raw = output(load, &args, suite, &[])?;
    fs::write(dir.join(format!("{name}.json")), &raw)?;
    let result: Value = serde_json::from_str(&raw)?;
    let validation = validate_load(&result);
    Ok(
        json!({"workload":name,"valid":validation.is_ok(),"error":validation.err().map(|e|e.to_string()),"raw":result}),
    )
}

/// The load generator's arguments for workload `name`, before its URL.
fn load_args<'a>(name: &str, connections: &'a str, duration: &'a str) -> Vec<&'a str> {
    let mut args = vec![
        "-o",
        "json",
        "-p",
        "r",
        "--latencies",
        "--fasthttp",
        "-c",
        connections,
        "-d",
        duration,
    ];
    args.extend_from_slice(workload_flags(name));
    args
}

/// The request-shaping load generator arguments of workload `name`.
fn workload_flags(name: &str) -> &'static [&'static str] {
    match name {
        "body" => &[
            "-m",
            "POST",
            "-H",
            "Content-Type:application/json",
            "-f",
            "scripts/body.json",
        ],
        "video" => &[
            "-H",
            "Cache-Control:no-store",
            "-H",
            "If-None-Match:\"benchmark-force-full-response\"",
        ],
        _ => &[],
    }
}
