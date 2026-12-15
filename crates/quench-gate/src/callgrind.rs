//! The callgrind reader of the AOT per-function table (`--functions`): each run's dump, read into
//! the self instructions of each function it names.

use std::{collections::BTreeMap, fs, path::Path};

use crate::ir::Ir;

/// The length of a Rust path separator (`::`), in bytes.
const PATH_SEPARATOR_LEN: usize = 2;

/// One callgrind dump: the self instructions of each function in it.
#[derive(Default)]
pub(crate) struct Dump {
    pub(crate) functions: BTreeMap<String, Ir>,
}

/// A function's name as the table shows it: the item without its module path, with the host
/// type argument and callgrind's recursion suffix dropped; code without a symbol (JIT output) is
/// one row.
fn short_name(full: &str) -> String {
    if full.starts_with("0x") {
        return "(jit code)".to_owned();
    }
    let full = full.split('\'').next().unwrap_or(full);
    let full = full
        .replace("::<", "<")
        .replace("<quench::host::node_host::NodeHost, ", "<")
        .replace("<quench::host::node_host::NodeHost>", "");
    let mut segments = path_segments(&full);
    let last = segments.pop().unwrap_or_default();
    match segments.pop() {
        Some(owner) if last.starts_with("{{") => format!("{}::{last}", owner),
        Some(owner) if owner.starts_with('<') => {
            let inner = owner.trim_start_matches('<').trim_end_matches('>');
            let inner = inner.split(" as ").next().unwrap_or(inner);
            let inner = inner.split('<').next().unwrap_or(inner);
            format!("{}::{last}", inner.rsplit("::").next().unwrap_or(inner))
        }
        _ => last.to_owned(),
    }
}

/// The segments of a `::` path at angle depth 0, the item last. Its impl type (`<Vm>::f`) or its
/// function (`f::{{closure}}`) is the one before.
fn path_segments(full: &str) -> Vec<&str> {
    let (mut segments, mut depth, mut start) = (Vec::new(), 0usize, 0usize);
    let bytes = full.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'<' => depth += 1,
            b'>' => depth = depth.saturating_sub(1),
            b':' if depth == 0 && bytes.get(index + 1) == Some(&b':') => {
                segments.push(&full[start..index]);
                start = index + PATH_SEPARATOR_LEN;
                index += 1;
            }
            _ => {}
        }
        index += 1;
    }
    segments.push(&full[start..]);
    segments
}

/// Every callgrind dump in `directory`, in dump order. Callgrind compresses a name to `(id)`
/// after its first use, across the dumps of one run, so the dumps are read in order.
pub(crate) fn dumps(directory: &Path) -> Result<Vec<Dump>, String> {
    let mut numbered = Vec::new();
    for entry in
        fs::read_dir(directory).map_err(|error| format!("{}: {error}", directory.display()))?
    {
        let path = entry.map_err(|error| error.to_string())?.path();
        let Some(index) = path
            .extension()
            .and_then(|extension| extension.to_str()?.parse::<u64>().ok())
        else {
            continue;
        };
        numbered.push((index, path));
    }
    numbered.sort_unstable();
    let mut names: BTreeMap<String, String> = BTreeMap::new();
    let mut result = Vec::new();
    for (_, path) in numbered {
        let text =
            fs::read_to_string(&path).map_err(|error| format!("{}: {error}", path.display()))?;
        result.push(parse_dump(&text, &mut names));
    }
    Ok(result)
}

/// Resolves a callgrind name (`fn=`, `cfn=`): `(id) name` names the id, `(id)` alone refers back
/// to an earlier name, and a bare name is its own id. Returns the name's short form, if known.
fn resolve_name(rest: &str, names: &mut BTreeMap<String, String>) -> Option<String> {
    let (id, name) = match rest.strip_prefix('(').and_then(|rest| rest.split_once(')')) {
        Some((id, name)) => (id.to_owned(), name.trim()),
        None => (rest.to_owned(), rest),
    };
    if !name.is_empty() {
        names.insert(id.clone(), short_name(name));
    }
    names.get(&id).cloned()
}

/// One dump's text: the self cost of each function in it.
fn parse_dump(text: &str, names: &mut BTreeMap<String, String>) -> Dump {
    let mut dump = Dump::default();
    let mut current: Option<String> = None;
    let mut after_call = false;
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("fn=") {
            current = resolve_name(rest, names);
        } else if let Some(rest) = line.strip_prefix("cfn=") {
            resolve_name(rest, names);
        } else if line.starts_with("calls=") {
            after_call = true;
        } else if line
            .starts_with(|first: char| first.is_ascii_digit() || matches!(first, '+' | '-' | '*'))
        {
            // A cost line: position(s), then the instruction count. The line after `calls=`
            // is the call's inclusive cost, not this function's own.
            if std::mem::take(&mut after_call) {
                continue;
            }
            let (Some(function), Some(count)) = (&current, last_count(line)) else {
                continue;
            };
            let slot = dump.functions.entry(function.clone()).or_default();
            *slot = *slot + count;
        }
    }
    dump
}

/// The last whitespace-separated token of a cost line, as its instruction count.
fn last_count(line: &str) -> Option<Ir> {
    line.split_whitespace()
        .last()
        .and_then(|count| count.parse().ok())
}
