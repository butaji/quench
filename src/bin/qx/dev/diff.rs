//! `qx diff [-u] REV1 REV2 [FILE]`: what a source edit does to the bytecode and its cost, function
//! by function. Each revision's sources come from `git show` (REV `.` is the working tree) and run
//! through the run-time loading path: a `.lua` FILE is compiled by that revision's Lua compiler,
//! a `.qc` FILE by the QuenchCode compiler, and with no FILE the Lua compiler's own sources
//! (as one unit) are compiled.

use std::collections::HashMap;
use std::process::Command;

use super::opcost::OpCosts;
use super::cost::{Report, reports};
use super::session::{LUA_SOURCES, Session, is_lua, root};

/// The revision that means the working tree.
const WORKTREE: &str = ".";
const UNIFIED: &str = "-u";
const COMPILER_NAME: &str = "lua-compiler";

/// `path` of the crate as `rev` has it.
fn source(rev: &str, path: &str) -> Result<String, String> {
    if rev == WORKTREE {
        return std::fs::read_to_string(root().join(path)).map_err(|e| format!("{path}: {e}"));
    }
    let out = Command::new("git").current_dir(root()).args(["show", &format!("{rev}:./{path}")]).output().map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(format!("{rev}:{path}: {}", String::from_utf8_lossy(&out.stderr).trim()));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Every function of the program `file` (the Lua compiler when `None`) as revision `rev` has it.
fn functions(rev: &str, file: Option<&str>) -> Result<Vec<Report>, String> {
    let lua_sources: Vec<String> = LUA_SOURCES.iter().map(|p| source(rev, p)).collect::<Result<_, _>>()?;
    let costs = OpCosts::load()?;
    match file {
        None => {
            let mut s = Session::new()?;
            let p = s.compile_qc(lua_sources.concat().as_bytes(), COMPILER_NAME)?;
            Ok(reports(&mut s.vm, &p, &costs))
        }
        Some(f) if is_lua(f) => {
            let mut s = Session::with_lua(&lua_sources)?;
            let p = s.compile_lua(source(rev, f)?.as_bytes(), f)?;
            Ok(reports(&mut s.vm, &p, &costs))
        }
        Some(f) => {
            let mut s = Session::new()?;
            let p = s.compile_qc(source(rev, f)?.as_bytes(), f)?;
            Ok(reports(&mut s.vm, &p, &costs))
        }
    }
}

/// `diff -u` of two listings.
fn unified(old: &str, new: &str) -> Result<String, String> {
    let dir = std::env::temp_dir();
    let tag = std::process::id();
    let (a, b) = (dir.join(format!("qx-{tag}-old")), dir.join(format!("qx-{tag}-new")));
    std::fs::write(&a, old).and_then(|()| std::fs::write(&b, new)).map_err(|e| e.to_string())?;
    let out = Command::new("diff").args(["-u", "--label", "old", "--label", "new"]).arg(&a).arg(&b).output().map_err(|e| e.to_string())?;
    // Both files are removed even when the first removal fails.
    let (ra, rb) = (std::fs::remove_file(&a), std::fs::remove_file(&b));
    let _ = ra.and(rb);
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

fn by_path(rs: &[Report]) -> HashMap<&str, &Report> {
    rs.iter().map(|r| (r.path.as_str(), r)).collect()
}

/// The change from `old` to `new`, one line (and with `listing` its diff) per changed function.
fn compare(old: &[Report], new: &[Report], listing: bool) -> Result<usize, String> {
    let (before, after) = (by_path(old), by_path(new));
    let mut changed = 0;
    for path in old.iter().chain(new).map(|r| r.path.as_str()).collect::<std::collections::BTreeSet<_>>() {
        match (before.get(path), after.get(path)) {
            (Some(a), Some(b)) if a.listing == b.listing => continue,
            (Some(a), Some(b)) => {
                println!("~ {path}: ins {} -> {}, cost {} -> {} ({:+})", a.ins, b.ins, a.cost, b.cost, i64::from(b.cost) - i64::from(a.cost));
                if listing {
                    println!("{}", unified(&a.listing, &b.listing)?);
                }
            }
            (Some(a), None) => println!("- {path}: ins {}, cost {}", a.ins, a.cost),
            (None, Some(b)) => println!("+ {path}: ins {}, cost {}", b.ins, b.cost),
            (None, None) => {}
        }
        changed += 1;
    }
    Ok(changed)
}

pub fn command(args: &[String]) -> Result<(), String> {
    let listing = args.first().is_some_and(|a| a == UNIFIED);
    let [rev1, rev2, file @ ..] = &args[usize::from(listing)..] else { return Err("usage: qx diff [-u] REV1 REV2 [FILE]".into()) };
    let file = file.first().map(String::as_str);
    let (old, new) = (functions(rev1, file)?, functions(rev2, file)?);
    let cost = |rs: &[Report]| rs.iter().map(|r| i64::from(r.cost)).sum::<i64>();
    let changed = compare(&old, &new, listing)?;
    println!("{changed} of {} functions differ; total cost {} -> {} ({:+})", old.len().max(new.len()), cost(&old), cost(&new), cost(&new) - cost(&old));
    Ok(())
}
