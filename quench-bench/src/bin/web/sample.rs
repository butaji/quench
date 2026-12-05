//! Starts one framework server, waits for it, verifies it and measures each workload.

use super::*;
use serde_json::{Value, json};
use std::{
    fs::{self, File},
    net::TcpStream,
    path::Path,
    process::Command,
    thread,
    time::Instant,
};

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
    let startup_ms = start.elapsed().as_secs_f64() * 1000.;
    let memory_before = fs::read_to_string(format!("/proc/{}/status", server.0.id())).ok();
    let checks = validate(suite, dir);
    let mut samples = Vec::new();
    for (name, path, connections) in [
        ("ping", "/", "500"),
        ("query", "/id/1?name=bun", "500"),
        ("body", "/json", "500"),
        ("video", "/video", "10"),
    ] {
        let error = checks.iter().find(|(key, value)| {
            (key.as_str() == name || (name == "query" && key.as_str() == "query-dynamic"))
                && value.as_str() != "passed"
        });
        if let Some((_, error)) = error {
            samples.push(json!({"workload":name,"valid":false,"error":error}));
            continue;
        }
        if seconds == 0 {
            samples.push(json!({"workload":name,"valid":true,"verification_only":true}));
            continue;
        }
        let url = format!("{URL}{path}");
        let duration = format!("{seconds}s");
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
            &duration,
        ];
        if name == "body" {
            args.extend([
                "-m",
                "POST",
                "-H",
                "Content-Type:application/json",
                "-f",
                "scripts/body.json",
            ]);
        }
        if name == "video" {
            args.extend([
                "-H",
                "Cache-Control:no-store",
                "-H",
                "If-None-Match:\"benchmark-force-full-response\"",
            ]);
        }
        args.push(&url);
        let raw = output(load, &args, suite, &[])?;
        fs::write(dir.join(format!("{name}.json")), &raw)?;
        let result: Value = serde_json::from_str(&raw)?;
        let validation = validate_load(&result);
        samples.push(json!({"workload":name,"valid":validation.is_ok(),"error":validation.err().map(|e|e.to_string()),"raw":result}));
    }
    let memory_after = fs::read_to_string(format!("/proc/{}/status", server.0.id())).ok();
    let valid = samples.iter().all(|s| s["valid"] == true);
    Ok(
        json!({"valid":valid,"startup_ms":startup_ms,"correctness":checks,"workloads":samples,"linux_proc_status_before":memory_before,"linux_proc_status_after":memory_after}),
    )
}
