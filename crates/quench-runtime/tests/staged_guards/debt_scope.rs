//! The derivation debt's scope, derived from the crate graph rather than listed: every workspace
//! crate that reaches `quench-runtime` (its staged rows, its facts and the Emit stage) through its
//! dependencies can decide an opcode's meaning by hand, so each is scanned whole. A crate split or
//! a new tier crate joins the scan by depending on the runtime; none can hide from it, as the AOT
//! compiler's type analysis once did behind a directory list.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// The crate whose rows, facts and emitters a hand-written decision would bypass.
const SEMANTICS_CRATE: &str = "quench-runtime";

/// Directories of a crate that hold no production code: tests, benches, examples, build output.
const NON_PRODUCTION: &[&str] = &["tests", "benches", "examples", "target", "fixtures"];

/// The workspace's members, as paths relative to the workspace root (`[workspace] members`).
fn members(workspace: &Path) -> Vec<String> {
    let manifest =
        std::fs::read_to_string(workspace.join("Cargo.toml")).expect("workspace manifest");
    let list = manifest
        .split("members = [")
        .nth(1)
        .and_then(|rest| rest.split(']').next())
        .expect("workspace members");
    list.split(',')
        .filter_map(|entry| {
            entry
                .trim()
                .strip_prefix('"')?
                .strip_suffix('"')
                .map(str::to_owned)
        })
        .collect()
}

/// A member's package name and the workspace crates its production dependencies name (any
/// `[dependencies]`, `[build-dependencies]` or target-specific one; never `[dev-dependencies]`).
fn package(workspace: &Path, member: &str, names: &BTreeSet<String>) -> (String, BTreeSet<String>) {
    let manifest = std::fs::read_to_string(workspace.join(member).join("Cargo.toml"))
        .expect("member manifest");
    let (mut name, mut depends, mut section) = (String::new(), BTreeSet::new(), String::new());
    for line in manifest.lines().map(str::trim) {
        if line.starts_with('[') {
            line.clone_into(&mut section);
            continue;
        }
        let key = line.split(['=', '.', ' ']).next().unwrap_or("");
        if section == "[package]" && key == "name" {
            line.split('"').nth(1).unwrap_or("").clone_into(&mut name);
        }
        if section.contains("dependencies")
            && !section.contains("dev-dependencies")
            && names.contains(key)
        {
            depends.insert(key.to_owned());
        }
    }
    (name, depends)
}

/// The package names that reach `SEMANTICS_CRATE` through their dependencies, with the crates it builds on.
fn reaching_crates(packages: &BTreeMap<String, (String, BTreeSet<String>)>) -> BTreeSet<String> {
    // Upward: every crate that depends on the runtime. Downward: every crate the runtime builds on, the
    // b-jit's stencils among them, whose rows are the runtime's own code compiled ahead.
    let mut reaching = BTreeSet::from([SEMANTICS_CRATE.to_owned()]);
    while let Some(next) = packages.iter().find(|(name, (_, depends))| {
        !reaching.contains(*name) && depends.iter().any(|d| reaching.contains(d))
    }) {
        reaching.insert(next.0.clone());
    }
    let mut below = vec![SEMANTICS_CRATE.to_owned()];
    while let Some(name) = below.pop() {
        for depend in packages
            .get(&name)
            .map(|(_, depends)| depends.clone())
            .unwrap_or_default()
        {
            if reaching.insert(depend.clone()) {
                below.push(depend);
            }
        }
    }
    reaching
}

/// The scan roots of one member directory `member`, relative to `src`, less its `NON_PRODUCTION` entries.
fn member_roots(src: &Path, member: &str) -> Vec<String> {
    // Keyed as the debt file names them: `crates/x` is `../../x` from `src`, any other member `../../../member`.
    let base = member.strip_prefix("crates/").map_or_else(
        || format!("../../../{member}"),
        |inner| format!("../../{inner}"),
    );
    let mut roots = Vec::new();
    for entry in std::fs::read_dir(src.join(&base))
        .expect("member directory")
        .map(Result::unwrap)
    {
        let part = entry.file_name().to_string_lossy().into_owned();
        let source = entry.path().is_dir() || part.ends_with(".rs");
        if !source || NON_PRODUCTION.contains(&part.as_str()) {
            continue;
        }
        roots.push(format!("{base}/{part}"));
    }
    roots
}

/// The scan's roots relative to `src` of this crate (`""` for this crate itself): each member that
/// reaches `SEMANTICS_CRATE`, whole, less its `NON_PRODUCTION` directories.
pub(super) fn debt_roots(src: &Path) -> Vec<String> {
    let workspace = src.join("../../..");
    let members = members(&workspace);
    let mut names = BTreeSet::new();
    for member in &members {
        names.insert(member.rsplit('/').next().unwrap_or(member).to_owned());
    }
    let packages: BTreeMap<String, (String, BTreeSet<String>)> = members
        .iter()
        .map(|member| {
            let (name, depends) = package(&workspace, member, &names);
            (name, (member.clone(), depends))
        })
        .collect();
    let reaching = reaching_crates(&packages);
    let mut roots = vec![String::new()];
    for (name, (member, _)) in &packages {
        if name == SEMANTICS_CRATE || !reaching.contains(name) {
            continue;
        }
        roots.extend(member_roots(src, member));
    }
    roots
}
