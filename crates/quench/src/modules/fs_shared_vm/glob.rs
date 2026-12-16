//! `fs.glob`, `fs.globSync` and `fs.promises.glob` (`internal/fs/glob.js`): the paths under
//! `cwd` that match any of the patterns and none of the exclusions.

use super::api::{Call, Reply};
use crate::modules::js::{get, is_undefined, node_state, put, Context, Outcome};
use crate::modules::path_algorithms::posix;
use crate::modules::path_glob::Glob;
use crate::modules::process_state::ProcessCwd;
use quench_runtime::{RootId, RootedError};
use std::collections::{HashSet, VecDeque};
use std::path::{Path, PathBuf};
use crate::modules::node_errors_shared_vm::ensure_built;

/// A compiled pattern: what a path relative to the walk's root must match.
struct Pattern {
    expression: Glob,
    /// `a/**` also names `a` itself; `**` names the root.
    prefix: Option<Glob>,
    /// A pattern ending in `/` matches only directories.
    directories_only: bool,
    /// Entries whose name starts with `.` match only a pattern naming one.
    dot: bool,
    /// The literal leading segments, where the walk starts.
    base: String,
    /// The segments below `base` a match may have, unless `**` reaches any depth.
    depth: Option<usize>,
}

/// `glob(pattern, options)` takes two arguments.
const GLOB_ARGUMENTS: usize = 2;
/// A brace alternative's bounds: the index of its start and of its end.
const ALTERNATIVE_BOUNDS: usize = 2;
const GLOB_CHARACTERS: &[char] = &['*', '?', '[', '{'];
const GLOBSTAR: &str = "**";

/// `{a,b}` alternatives, expanded (innermost first) into separate patterns.
fn expand_braces(pattern: &str) -> Vec<String> {
    let Some(open) = pattern.find('{') else {
        return vec![pattern.to_owned()];
    };
    let mut depth = 0;
    let mut close = None;
    let mut commas = Vec::new();
    for (index, character) in pattern[open..].char_indices() {
        match character {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    close = Some(open + index);
                    break;
                }
            }
            ',' if depth == 1 => commas.push(open + index),
            _ => {}
        }
    }
    let Some(close) = close.filter(|_| !commas.is_empty()) else {
        return vec![pattern.to_owned()];
    };
    let mut bounds = vec![open];
    bounds.extend(&commas);
    bounds.push(close);
    let (before, after) = (&pattern[..open], &pattern[close + 1..]);
    bounds
        .windows(ALTERNATIVE_BOUNDS)
        .flat_map(|pair| {
            expand_braces(&format!(
                "{before}{}{after}",
                &pattern[pair[0] + 1..pair[1]]
            ))
        })
        .collect()
}

fn compile(source: &str) -> Result<Glob, RootedError> {
    let glob = Glob::new(source);
    glob.matches("")
        .map(|_| glob)
        .ok_or_else(|| RootedError::host(format!("invalid glob class in {source}")))
}

impl Pattern {
    fn new(pattern: &str) -> Result<Vec<Self>, RootedError> {
        expand_braces(pattern)
            .iter()
            .map(|expanded| Self::single(expanded))
            .collect()
    }

    fn single(pattern: &str) -> Result<Self, RootedError> {
        let directories_only = pattern.ends_with('/') && pattern.len() > 1;
        let normalized = posix::normalize_str(pattern);
        let normalized = normalized.trim_end_matches('/');
        let normalized = if normalized.is_empty() {
            "/"
        } else {
            normalized
        };
        let segments: Vec<&str> = normalized.split('/').collect();
        let literal = segments
            .iter()
            .take_while(|segment| !segment.contains(GLOB_CHARACTERS))
            .count();
        // The last segment is what the walk lists, so at least it is matched.
        let literal = literal.min(segments.len() - 1);
        let base = segments[..literal].join("/");
        let base = if base.is_empty() && normalized.starts_with('/') {
            "/".to_owned()
        } else {
            base
        };
        let depth = (!segments.contains(&GLOBSTAR)).then_some(segments.len() - literal);
        let prefix = if normalized == GLOBSTAR {
            Some(compile("")?)
        } else {
            normalized.strip_suffix("/**").map(compile).transpose()?
        };
        Ok(Self {
            expression: compile(normalized)?,
            prefix,
            directories_only,
            dot: segments
                .iter()
                .any(|segment| segment.starts_with('.') && *segment != "." && *segment != ".."),
            base,
            depth,
        })
    }

    fn matches(&self, path: &str, directory: bool) -> bool {
        if self.directories_only && !directory {
            return false;
        }
        let hidden = path
            .split('/')
            .any(|segment| segment.starts_with('.') && segment != ".");
        if hidden && !self.dot {
            return false;
        }
        let prefixed = self
            .prefix
            .as_ref()
            .is_some_and(|prefix| prefix.matches(path) == Some(true));
        // The walk's root is named only by a pattern that reaches zero segments below it.
        prefixed || (!path.is_empty() && self.expression.matches(path) == Some(true))
    }

    /// Whether a match may sit `depth` segments below the walk's base.
    fn within(&self, depth: usize) -> bool {
        self.depth.is_none_or(|limit| depth <= limit)
    }

    /// Whether the walk descends into a directory `depth` segments below the base.
    fn deeper(&self, depth: usize) -> bool {
        self.depth.is_none_or(|limit| depth < limit)
    }
}

/// An exclusion: a function of the path (or its `Dirent`), or patterns.
enum Exclude {
    None,
    Function(RootId),
    Patterns(Vec<Pattern>),
}

/// `validateStringArrayOrFunction` reads: `patterns` is a string or an array of strings.
fn strings(c: &mut Context<'_>, value: RootId, name: &str) -> Result<Vec<String>, RootedError> {
    if let Some(text) = c.string_text(value)? {
        return Ok(vec![text]);
    }
    ensure_built(!c.is_array_rooted(value)?, || crate::modules::util_shared_vm::argument_type_error(
            c, value, name, "string",
        ))?;
    let mut texts = Vec::new();
    for (index, item) in c.array_like_values_rooted(value)?.into_iter().enumerate() {
        match c.string_text(item)? {
            Some(text) => texts.push(text),
            None => {
                return Err(crate::modules::util_shared_vm::argument_type_error(
                    c,
                    item,
                    &format!("{name}[{index}]"),
                    "string",
                )?);
            }
        }
    }
    Ok(texts)
}

/// The patterns `sources` expand to, in order.
fn compile_patterns(sources: &[String]) -> Result<Vec<Pattern>, RootedError> {
    let expanded = sources
        .iter()
        .map(|source| Pattern::new(source))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(expanded.into_iter().flatten().collect())
}

/// A path the walk visits: where it is on the host and the text a match reports.
struct Entry {
    io: PathBuf,
    shown: String,
    directory: bool,
    kind: i32,
    depth: usize,
}

impl Entry {
    /// The text a match reports: the walk's root is `.`.
    fn shown_text(&self) -> &str {
        if self.shown.is_empty() {
            "."
        } else {
            self.shown.as_str()
        }
    }
}

/// What a walk has matched so far: each path once, in walk order.
#[derive(Default)]
struct Found {
    reported: HashSet<String>,
    results: Vec<RootId>,
}

/// The walk's first entry for `pattern` under `cwd`, when its literal base exists.
fn start_entry(root: &ProcessCwd, cwd: &str, pattern: &Pattern) -> Option<Entry> {
    let shown = pattern.base.clone();
    let resolved = posix::resolve_strings(&[cwd.to_owned(), shown.clone()], cwd);
    let io = root.resolve_io_path(Path::new(&resolved));
    let metadata = std::fs::symlink_metadata(&io).ok()?;
    Some(Entry {
        io,
        shown,
        directory: metadata.is_dir(),
        kind: super::dir::entry_type(metadata.file_type()),
        depth: 0,
    })
}

/// The matches of `patterns` under `cwd`, each reported once in walk order.
fn walk(
    c: &mut Context<'_>,
    cwd: &str,
    patterns: &[Pattern],
    exclude: &Exclude,
    with_types: bool,
) -> Outcome {
    let mut found = Found::default();
    let root = node_state(c).borrow().cwd.clone();
    for pattern in patterns {
        if let Some(start) = start_entry(&root, cwd, pattern) {
            walk_pattern(c, pattern, start, exclude, with_types, &mut found)?;
        }
    }
    c.array_rooted(&found.results)
}

/// Walks the tree below `start` breadth-first, recording the entries `pattern` matches.
fn walk_pattern(
    c: &mut Context<'_>,
    pattern: &Pattern,
    start: Entry,
    exclude: &Exclude,
    with_types: bool,
    found: &mut Found,
) -> Result<(), RootedError> {
    let mut queue = VecDeque::from([start]);
    while let Some(entry) = queue.pop_front() {
        if excluded(c, exclude, &entry, entry.shown_text(), with_types)? {
            continue;
        }
        record_match(c, pattern, &entry, with_types, found)?;
        if entry.directory && pattern.deeper(entry.depth) {
            push_children(&mut queue, &entry);
        }
    }
    Ok(())
}

/// Reports `entry` when `pattern` matches it and it has not been reported yet.
fn record_match(
    c: &mut Context<'_>,
    pattern: &Pattern,
    entry: &Entry,
    with_types: bool,
    found: &mut Found,
) -> Result<(), RootedError> {
    if pattern.within(entry.depth)
        && pattern.matches(&entry.shown, entry.directory)
        && found.reported.insert(entry.shown.clone())
    {
        found
            .results
            .push(report(c, entry, entry.shown_text(), with_types)?);
    }
    Ok(())
}

/// Queues the children of the directory `entry`, in listing order, one level deeper.
fn push_children(queue: &mut VecDeque<Entry>, entry: &Entry) {
    let Ok(children) = crate::modules::fs_directory_shared_vm::scan(&entry.io) else {
        return;
    };
    for child in children {
        let name = child.name.to_string_lossy().into_owned();
        let io = entry.io.join(&child.name);
        let kind = super::dir::resolve_kind(child.kind, &io);
        let shown = if entry.shown.is_empty() {
            name
        } else {
            super::ops::join_shown(&entry.shown, &name)
        };
        queue.push_back(Entry {
            io,
            shown,
            directory: kind == super::UV_DIRENT_DIR,
            kind,
            depth: entry.depth + 1,
        });
    }
}

fn report(c: &mut Context<'_>, entry: &Entry, shown: &str, with_types: bool) -> Outcome {
    if !with_types {
        return Ok(c.string_rooted(shown));
    }
    let name = shown.rsplit('/').next().unwrap_or(shown);
    let parent = posix::dirname_str(shown);
    let name = c.string_rooted(name);
    super::dir::dirent(c, name, entry.kind, &parent)
}

fn excluded(
    c: &mut Context<'_>,
    exclude: &Exclude,
    entry: &Entry,
    shown: &str,
    with_types: bool,
) -> Result<bool, RootedError> {
    match exclude {
        Exclude::None => Ok(false),
        Exclude::Patterns(patterns) => Ok(patterns
            .iter()
            .any(|pattern| pattern.matches(&entry.shown, entry.directory))),
        Exclude::Function(function) => {
            let argument = report(c, entry, shown, with_types)?;
            let undefined = c.undefined();
            let verdict = c.call_rooted(*function, undefined, &[argument])?;
            c.truthy_rooted(verdict)
        }
    }
}

/// `options[name]`, which is `undefined` when no options were given.
fn option_field(c: &mut Context<'_>, options: RootId, name: &str) -> Outcome {
    if is_undefined(c, options) {
        Ok(c.undefined())
    } else {
        get(c, options, name)
    }
}

/// `options`, when given, is an object that is not a function.
fn check_options(c: &mut Context<'_>, options: RootId) -> Result<(), RootedError> {
    if !is_undefined(c, options)
        && (!c.is_object_rooted(options)? || c.is_callable_rooted(options)?)
    {
        return Err(crate::modules::util_shared_vm::argument_type_error(
            c, options, "options", "Object",
        )?);
    }
    Ok(())
}

/// The walk's root: `options.cwd` (a path or file URL) against the process's working directory.
fn working_directory(c: &mut Context<'_>, options: RootId) -> Result<String, RootedError> {
    let current = node_state(c).borrow().cwd.clone();
    let current = current
        .current_path()
        .map_err(|error| RootedError::host(error.to_string()))?
        .to_string_lossy()
        .into_owned();
    let cwd = option_field(c, options, "cwd")?;
    if is_undefined(c, cwd) {
        return Ok(current);
    }
    let cwd = crate::modules::url_shared_vm::to_path_if_file_url(c, cwd, &[cwd])?;
    match c.string_text(cwd)? {
        Some(cwd) => Ok(posix::resolve_strings(&[cwd], &current)),
        None => Err(crate::modules::util_shared_vm::argument_type_error(
            c, cwd, "paths[0]", "string",
        )?),
    }
}

/// `options.exclude`: a function that rejects paths, or the patterns that do.
fn exclusion(c: &mut Context<'_>, options: RootId) -> Result<Exclude, RootedError> {
    let exclude = option_field(c, options, "exclude")?;
    if is_undefined(c, exclude) {
        Ok(Exclude::None)
    } else if c.is_callable_rooted(exclude)? {
        Ok(Exclude::Function(exclude))
    } else if c.is_array_rooted(exclude)? {
        let sources = strings(c, exclude, "options.exclude")?;
        Ok(Exclude::Patterns(compile_patterns(&sources)?))
    } else {
        Err(
            crate::modules::util_shared_vm::argument_type_error_with_expected(
                c,
                exclude,
                "options.exclude",
                "of type function or string[]",
            )?,
        )
    }
}

/// `globSync(pattern, { cwd, exclude, withFileTypes })` and its asynchronous faces.
pub(crate) fn glob(c: &mut Context<'_>, call_args: &[RootId]) -> Call {
    let sources = strings(c, call_args[0], "patterns")?;
    let options = call_args[1];
    check_options(c, options)?;
    let cwd = working_directory(c, options)?;
    let exclude = exclusion(c, options)?;
    let with_types = option_field(c, options, "withFileTypes")?;
    let with_types = c.truthy_rooted(with_types)?;
    let patterns = compile_patterns(&sources)?;
    Ok(walk(c, &cwd, &patterns, &exclude, with_types).map(Reply::Value))
}

/// `fsPromises.glob(pattern, options)`: an async iterator over the matches.
pub(crate) fn promise_glob(c: &mut Context<'_>, _: RootId, call_args: &[RootId]) -> Outcome {
    let mut padded = call_args.to_vec();
    padded.resize(GLOB_ARGUMENTS, c.undefined());
    let Reply::Value(matches) = glob(c, &padded)?? else {
        return Err(RootedError::host("glob reports its matches as a value"));
    };
    let state = c.null_object_rooted()?;
    put(c, state, "entries", matches)?;
    let zero = c.number(0.0);
    put(c, state, "index", zero)?;
    super::dir::iterate_state(c, state)
}
