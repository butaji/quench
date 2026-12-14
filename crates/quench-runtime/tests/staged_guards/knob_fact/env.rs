//! The environment knobs of the knob table: each `QUENCH_*` name that Rust and script code names, with the
//! files that read and write it. A `const` alias of a knob resolves to that knob where its identifier is used.

use super::*;

/// The knob names a Rust code line reads or writes as a whole string literal (`"QUENCH_X"`), as the
/// name of a build-script `rustc-env=` output, or as a `process.env.` read in embedded JavaScript. A name
/// inside a longer string is a label the program prints (`"QUENCH_FACT_STATS {..}"`), not a variable it reads.
fn rust_knob_names(line: &str) -> Vec<(String, usize)> {
    let bytes = line.as_bytes();
    knob_names(line)
        .into_iter()
        .filter(|(name, end)| {
            let start = end - name.len();
            let quoted = start > 0 && bytes[start - 1] == b'"' && bytes.get(*end) == Some(&b'"');
            quoted
                || line[..start].ends_with("rustc-env=")
                || line[..start].ends_with("process.env.")
        })
        .collect()
}

/// The `const NAME: &str = "QUENCH_*"` aliases of the Rust sources: per file, each identifier's knob, and
/// across the tree each identifier's knob, or `None` where two files name different knobs for it.
struct Aliases<'a> {
    per_file: BTreeMap<&'a str, BTreeMap<String, String>>,
    global: BTreeMap<String, Option<String>>,
}

impl<'a> Aliases<'a> {
    /// Resolve ambiguity and shadowing once per file, retaining only possible matches.
    fn candidates(&self, source: &Source) -> Vec<(&str, &str)> {
        let local = self.per_file.get(source.path.as_str());
        self.global
            .iter()
            .filter_map(|(ident, shared)| {
                let knob = local.and_then(|own| own.get(ident)).or(shared.as_ref())?;
                source
                    .text
                    .contains(ident)
                    .then_some((ident.as_str(), knob.as_str()))
            })
            .collect()
    }

    /// The aliases the Rust sources define.
    fn of(sources: &'a [Source]) -> Self {
        let mut aliases = Aliases {
            per_file: BTreeMap::new(),
            global: BTreeMap::new(),
        };
        for source in sources
            .iter()
            .filter(|source| source.rust && source.text.contains("QUENCH_"))
        {
            for line in code_lines(source).filter(|line| is_knob_alias(line)) {
                let ident = line
                    .split_once("const ")
                    .and_then(|(_, rest)| rest.split_once(':'))
                    .map(|(ident, _)| ident.trim().to_owned());
                if let (Some(ident), Some((knob, _))) =
                    (ident, rust_knob_names(line).into_iter().next())
                {
                    aliases
                        .per_file
                        .entry(source.path.as_str())
                        .or_default()
                        .insert(ident.clone(), knob.clone());
                    let entry = aliases
                        .global
                        .entry(ident)
                        .or_insert_with(|| Some(knob.clone()));
                    if entry.as_deref() != Some(knob.as_str()) {
                        *entry = None;
                    }
                }
            }
        }
        aliases
    }
}

/// The knobs a Rust code line names: its own `QUENCH_*` names, and the knob of each alias whose identifier
/// the line uses, resolved in the line's own file first.
fn rust_line_knobs(line: &str, aliases: &[(&str, &str)]) -> BTreeSet<String> {
    let mut names: BTreeSet<String> = rust_knob_names(line)
        .into_iter()
        .map(|(knob, _)| knob)
        .collect();
    for &(ident, knob) in aliases {
        if !word_positions(line, ident).is_empty() {
            names.insert(knob.to_owned());
        }
    }
    names
}

/// The knobs a line uses, each with whether the line sets it. A Rust line sets all of its knobs when it
/// holds a write token; a script line sets a knob its name is followed by a lone `=` for.
fn line_uses(source: &Source, line: &str, aliases: &[(&str, &str)]) -> Vec<(String, bool)> {
    if !source.rust {
        return knob_names(line)
            .into_iter()
            .map(|(knob, end)| {
                let bytes = line.as_bytes();
                let sets = bytes.get(end) == Some(&b'=') && bytes.get(end + 1) != Some(&b'=');
                (knob, sets)
            })
            .collect();
    }
    // The alias definition names its knob without reading or writing it.
    if is_knob_alias(line) {
        return Vec::new();
    }
    let sets = WRITE_TOKENS.iter().any(|token| line.contains(token));
    rust_line_knobs(line, aliases)
        .into_iter()
        .map(|knob| (knob, sets))
        .collect()
}

/// Every `QUENCH_*` name a Rust code line names: the universe of the env items.
fn rust_knob_universe(sources: &[Source]) -> BTreeSet<String> {
    let mut universe = BTreeSet::new();
    for source in sources
        .iter()
        .filter(|source| source.rust && source.text.contains("QUENCH_"))
    {
        for line in code_lines(source) {
            universe.extend(rust_knob_names(line).into_iter().map(|(knob, _)| knob));
        }
    }
    universe
}

/// The environment knobs: every `QUENCH_*` name a Rust code line names, with its readers and writers.
/// A name only a script names is not a knob of the tree.
pub(super) fn env_items(sources: &[Source]) -> Vec<Item> {
    let aliases = Aliases::of(sources);
    let mut readers: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut writers: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for source in sources {
        let candidates = if source.rust {
            aliases.candidates(source)
        } else {
            Vec::new()
        };
        if candidates.is_empty() && !source.text.contains("QUENCH_") {
            continue;
        }
        for line in code_lines(source) {
            for (knob, sets) in line_uses(source, line, &candidates) {
                let uses = if sets { &mut writers } else { &mut readers };
                uses.entry(knob).or_default().insert(source.path.clone());
            }
        }
    }
    rust_knob_universe(sources)
        .into_iter()
        .map(|name| Item {
            kind: "env",
            readers: readers.remove(&name).unwrap_or_default(),
            writers: writers.remove(&name).unwrap_or_default(),
            name,
        })
        .collect()
}
