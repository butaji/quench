//! Measurement-only orchestration of the pinned upstream HTTP framework suite.
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::{Child, Command},
    time::Duration,
};

#[path = "web/checks.rs"]
mod checks;
#[path = "web/driver.rs"]
mod driver;
#[path = "web/sample.rs"]
mod sample;
use checks::*;
use driver::run;
use sample::*;

const UPSTREAM: &str = "f654bcd175165bce2e3c83b65eaecd8e34294ffd";
const URL: &str = "http://127.0.0.1:3000";
const STARTUP_TIMEOUT: Duration = Duration::from_secs(60);
const POLL: Duration = Duration::from_millis(100);
const COMMAND_TIMEOUT_SECS: u64 = 180;
const COMMAND_KILL_GRACE_SECS: u64 = 5;
const MAX_LOAD_SECS: u64 = 120;
const DEFAULT_TARGETS: &str = "quench/express,quench/fastify,quench/hono,node/express,node/fastify,node/hono,bun/elysia,bun/hono,bun/fastify";

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

/// The execution tier a board compares: every runtime without its JIT (the default, which
/// existing evidence was measured in), or every runtime with it as shipped and Quench in its default JIT mode.
#[derive(Clone, Copy, PartialEq)]
enum Mode {
    NoJit,
    Jit,
}

impl Mode {
    fn parse(name: &str) -> Result<Self> {
        match name {
            "nojit" => Ok(Self::NoJit),
            "jit" => Ok(Self::Jit),
            _ => Err(format!("unknown mode {name}; expected nojit or jit").into()),
        }
    }
    fn name(self) -> &'static str {
        match self {
            Self::NoJit => "nojit",
            Self::Jit => "jit",
        }
    }
    /// The arguments `runtime`'s server runs with, before its entry.
    fn server_args(self, runtime: &str) -> &'static [&'static str] {
        match (self, runtime) {
            (Self::NoJit, "node") => &["--jitless"],
            (Self::NoJit, "quench") => &["--no-jit"],
            _ => &[],
        }
    }
    /// The environment `runtime`'s server runs with.
    fn server_env(self, runtime: &str) -> &'static [(&'static str, &'static str)] {
        match (self, runtime) {
            (Self::NoJit, "bun") => &[("BUN_JSC_useJIT", "0")],
            (Self::Jit, "bun") => &[("BUN_JSC_useJIT", "1")],
            _ => &[],
        }
    }
    /// Evidence that `bin` runs in this mode: Node's own `execArgv`, Bun's dumped `useJIT`
    /// option, and Quench's acceptance of the flags its server runs with.
    fn proof(self, runtime: &str, bin: &str, suite: &Path) -> Result<String> {
        let args = self.server_args(runtime);
        let env = self.server_env(runtime);
        match runtime {
            "node" => {
                let probe = [args, &["-p", "process.execArgv.includes('--jitless')"]].concat();
                let proof = output(bin, &probe, suite, env)?;
                if proof.trim() != (self == Self::NoJit).to_string() {
                    return Err(format!("Node {} proof missing: {proof}", self.name()).into());
                }
                Ok(proof)
            }
            "bun" => {
                let proof = output(
                    bin,
                    &["-e", "0"],
                    suite,
                    &[env, &[("BUN_JSC_dumpOptions", "1")]].concat(),
                )?;
                let expected = format!("useJIT={}", self == Self::Jit);
                if !proof.contains(&expected) {
                    return Err(format!("Bun {} proof missing {expected}", self.name()).into());
                }
                Ok(proof)
            }
            _ => {
                output(bin, &[args, &["-e", "0"]].concat(), suite, env)?;
                Ok(format!("quench {} accepted {args:?}", self.name()))
            }
        }
    }
}
struct Server(Child);
impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
fn output(program: &str, args: &[&str], cwd: &Path, vars: &[(&str, &str)]) -> Result<String> {
    let result = Command::new("timeout")
        .arg(format!("--kill-after={COMMAND_KILL_GRACE_SECS}s"))
        .arg(format!("{COMMAND_TIMEOUT_SECS}s"))
        .arg(program)
        .args(args)
        .current_dir(cwd)
        .env_remove("NODE_OPTIONS")
        .env_remove("BUN_OPTIONS")
        .envs(vars.iter().copied())
        .output()?;
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    );
    if !result.status.success() {
        return Err(format!("{program} {args:?}: {text}").into());
    }
    Ok(text)
}
fn hash(path: &Path) -> Result<String> {
    Ok(output(
        "sha256sum",
        &[path.to_str().ok_or("non-UTF8 path")?],
        Path::new("."),
        &[],
    )?
    .split_whitespace()
    .next()
    .ok_or("missing hash")?
    .into())
}
fn executable(name: &str) -> Result<PathBuf> {
    if name.contains('/') {
        return Ok(fs::canonicalize(name)?);
    }
    env::split_paths(&env::var_os("PATH").ok_or("PATH missing")?)
        .map(|p| p.join(name))
        .find(|p| p.is_file())
        .ok_or_else(|| format!("executable missing: {name}").into())
}
fn curl(suite: &Path, path: &str, post: bool, headers: &Path, body: &Path) -> Result<()> {
    let url = format!("{URL}{path}");
    let mut args = vec![
        "--silent",
        "--show-error",
        "--noproxy",
        "*",
        "--max-time",
        "15",
        "-D",
        headers.to_str().unwrap(),
        "-o",
        body.to_str().unwrap(),
        "-w",
        "%{http_code}",
        "-H",
        "Cache-Control:no-store",
        "-H",
        "If-None-Match:\"benchmark-force-full-response\"",
    ];
    if post {
        args.extend([
            "-H",
            "Content-Type:application/json",
            "--data-binary",
            "@scripts/body.json",
        ]);
    }
    args.push(&url);
    if output("curl", &args, suite, &[])?.trim() != "200" {
        return Err(format!("non-200 response: {path}").into());
    }
    Ok(())
}
fn main() {
    if let Err(e) = run() {
        eprintln!("web: {e}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn rejects_failed_or_incomplete_load_reports() {
        let good = json!({"result":{"req1xx":0,"req2xx":10,"req3xx":0,"req4xx":0,"req5xx":0,"others":0,"rps":{"mean":10.0}}});
        assert!(validate_load(&good).is_ok());
        for invalid in [json!({}), json!({"result":{"rps":{"mean":10.0}}})] {
            assert!(validate_load(&invalid).is_err());
        }
        for (key, value) in [
            ("req2xx", json!(0)),
            ("req5xx", json!(1)),
            ("errors", json!({"timeout":1})),
        ] {
            let mut bad = good.clone();
            bad["result"][key] = value;
            assert!(validate_load(&bad).is_err());
        }
    }
}
