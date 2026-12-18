//! `qx laws [FILTER]`: the laws as executable checks, each run in its own process (a failed
//! assertion aborts under the release profile) and all at once on the available cores. A law is
//! either a Rust function written once with `laws!` (also a `cargo test`) or a Lua program of
//! `tests/lua` whose output must be its `.expected` file's.

use std::io::Read;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use super::session::root;

/// Wraps the law functions of a module (each marked `#[law]`; other items pass through): they
/// stay ordinary public functions, `LAWS` lists them for `qx laws`, and under `cargo test` each is
/// also a test, so a law has one body.
macro_rules! laws {
    (@collect [$($done:ident)*]) => {
        /// The module's laws by name.
        pub const LAWS: &[(&str, fn())] = &[$((stringify!($done), $done)),*];
        #[cfg(test)]
        mod as_tests {
            $(#[test] fn $done() { super::$done() })*
        }
    };
    (@collect [$($done:ident)*] $(#[doc = $d:literal])* #[law] fn $name:ident() $body:block $($rest:tt)*) => {
        $(#[doc = $d])* pub fn $name() $body
        $crate::dev::laws::laws!(@collect [$($done)* $name] $($rest)*);
    };
    (@collect [$($done:ident)*] $item:item $($rest:tt)*) => {
        $item
        $crate::dev::laws::laws!(@collect [$($done)*] $($rest)*);
    };
    ($($all:tt)*) => { $crate::dev::laws::laws!(@collect [] $($all)*); };
}
pub(crate) use laws;

/// A Rust law: its name and function.
pub type RustLaw = (&'static str, fn());

/// The law modules, by the prefix their laws are named with.
const MODULES: &[(&str, &[RustLaw])] = &[("mix", crate::qc::mix::tests::LAWS)];

/// Where the Lua conformance programs and their expected output are, under the crate root.
const LUA_DIR: &str = "tests/lua";
const LUA_PREFIX: &str = "lua";
/// The subcommand that runs one Rust law in this process.
pub const ONE: &str = "law";

enum Law {
    Rust(String),
    Lua(PathBuf),
}

fn all() -> Vec<(String, Law)> {
    let mut laws: Vec<(String, Law)> = MODULES
        .iter()
        .flat_map(|(m, ls)| ls.iter().map(move |(n, _)| (format!("{m}/{n}"), Law::Rust(format!("{m}/{n}")))))
        .collect();
    let mut programs: Vec<PathBuf> = std::fs::read_dir(root().join(LUA_DIR))
        .into_iter()
        .flatten()
        .filter_map(|e| Some(e.ok()?.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "lua"))
        .collect();
    programs.sort();
    for p in programs {
        let stem = p.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        laws.push((format!("{LUA_PREFIX}/{stem}"), Law::Lua(p)));
    }
    laws
}

/// `qx law NAME`: runs one Rust law here (what `qx laws` spawns).
pub fn one(args: &[String]) -> Result<(), String> {
    let name = args.first().ok_or("usage: qx law MODULE/NAME")?;
    let law = MODULES.iter().flat_map(|(m, ls)| ls.iter().map(move |(n, f)| (format!("{m}/{n}"), f))).find(|(n, _)| n == name);
    law.map(|(_, f)| f()).ok_or_else(|| format!("no law {name}"))
}

/// Runs `cmd` with stdout and stderr in one pipe, in order: its success and everything it wrote.
fn capture(mut cmd: Command) -> Result<(bool, String), String> {
    let (mut reader, writer) = std::io::pipe().map_err(|e| e.to_string())?;
    cmd.stdout(writer.try_clone().map_err(|e| e.to_string())?).stderr(writer);
    let mut child = cmd.spawn().map_err(|e| e.to_string())?;
    drop(cmd);
    let mut out = Vec::new();
    reader.read_to_end(&mut out).map_err(|e| e.to_string())?;
    let status = child.wait().map_err(|e| e.to_string())?;
    Ok((status.success(), String::from_utf8_lossy(&out).into_owned()))
}

/// Whether the law passed, and what to show when it did not.
fn check(law: &Law) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut cmd = Command::new(exe);
    match law {
        Law::Rust(name) => cmd.args([ONE, name]),
        Law::Lua(path) => {
            let file = path.file_name().unwrap_or_default();
            cmd.arg("run").arg(file).current_dir(path.parent().unwrap_or(&root().join(LUA_DIR)))
        }
    };
    let (ok, out) = capture(cmd)?;
    match law {
        Law::Rust(_) if ok => Ok(()),
        Law::Rust(_) => Err(out),
        Law::Lua(path) => {
            let want = std::fs::read_to_string(path.with_extension("expected")).map_err(|e| e.to_string())?;
            if out.trim_end() == want.trim_end() { Ok(()) } else { Err(format!("output differs from {}.expected:\n{out}", path.display())) }
        }
    }
}

/// Every selected law's outcome, run on all cores, in law order.
fn run_all(selected: &[(String, Law)]) -> Vec<(Duration, Result<(), String>)> {
    let next = AtomicUsize::new(0);
    let workers = std::thread::available_parallelism().map_or(1, usize::from);
    let results = std::sync::Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for _ in 0..workers {
            s.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some((_, law)) = selected.get(i) else { break };
                    let t = Instant::now();
                    let r = check(law);
                    results.lock().expect("a worker panicked").push((i, t.elapsed(), r));
                }
            });
        }
    });
    let mut rs = results.into_inner().expect("a worker panicked");
    rs.sort_by_key(|(i, ..)| *i);
    rs.into_iter().map(|(_, t, r)| (t, r)).collect()
}

pub fn command(args: &[String]) -> Result<(), String> {
    let filter = args.first().map_or("", String::as_str);
    let selected: Vec<_> = all().into_iter().filter(|(n, _)| n.contains(filter)).collect();
    let start = Instant::now();
    let outcomes = run_all(&selected);
    let mut failed = 0;
    for ((name, _), (took, r)) in selected.iter().zip(&outcomes) {
        match r {
            Ok(()) => println!("PASS {name} ({} ms)", took.as_millis()),
            Err(why) => {
                failed += 1;
                println!("FAIL {name} ({} ms)\n{}", took.as_millis(), why.lines().take(FAIL_LINES).collect::<Vec<_>>().join("\n"));
            }
        }
    }
    println!("passed {}, failed {failed} ({} ms)", selected.len() - failed, start.elapsed().as_millis());
    if failed == 0 { Ok(()) } else { Err(format!("{failed} laws failed")) }
}

/// Lines of a failing law's output shown.
const FAIL_LINES: usize = 12;
