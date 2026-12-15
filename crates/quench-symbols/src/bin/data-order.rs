//! Project a stream of Lackey data accesses onto lld input sections. Only
//! immutable data moves. The linker still assigns permissions and segments,
//! and a missing input section in a later build simply matches nothing.

use std::{
    collections::BTreeSet,
    env,
    fs::File,
    io::{self, BufRead, BufReader, Write},
};

/// A relocated constant belongs in RELRO even on a fixed-address link.
#[derive(Clone, Copy)]
enum Region {
    Constant,
    Relocated,
}

impl Region {
    const ALL: [Self; 2] = [Self::Constant, Self::Relocated];

    fn name(self) -> &'static str {
        match self {
            Self::Constant => ".rodata",
            Self::Relocated => ".data.rel.ro",
        }
    }
}

struct Section {
    region: Region,
    name: String,
    size: u64,
}

/// Both lld and Lackey print addresses in hexadecimal without a prefix.
fn hex(word: &str) -> Option<u64> {
    const HEXADECIMAL: u32 = 16;
    u64::from_str_radix(word, HEXADECIMAL).ok()
}

/// lld map rows are VMA, LMA, size, alignment and archive(member):(section).
/// The linker's own merged string and constant pools have no input selector.
fn input(line: &str) -> Option<(u64, Section)> {
    let (prefix, name) = line.strip_suffix(')')?.rsplit_once(":(")?;
    if prefix.ends_with("<internal>")
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_'))
    {
        return None;
    }
    let region = Region::ALL.into_iter().find(|r| {
        name.strip_prefix(r.name())
            .is_some_and(|s| s.starts_with('.'))
    })?;
    let mut columns = prefix.split_ascii_whitespace();
    let start = hex(columns.next()?)?;
    let size = hex(columns.nth(1)?)?;
    (size != 0).then(|| {
        (
            start,
            Section {
                region,
                name: name.to_owned(),
                size,
            },
        )
    })
}

/// Lackey emits a space before data operations and none before instructions.
fn address(line: &str) -> Option<u64> {
    let access = line
        .strip_prefix(" L ")
        .or_else(|| line.strip_prefix(" M "))?;
    hex(access.split_once(',')?.0)
}

fn order(map: impl BufRead, trace: impl BufRead, mut output: impl Write) -> io::Result<()> {
    let mut sections = Vec::new();
    for row in map.lines() {
        if let Some((base, section)) = input(&row?) {
            sections.push((base, section));
        }
    }
    sections.sort_unstable_by_key(|&(base, _)| base);
    let mut groups = Region::ALL.map(|_| Vec::new());
    let mut seen = BTreeSet::new();
    for line in trace.lines() {
        let Some(at) = address(&line?) else { continue };
        let end = sections.partition_point(|&(base, _)| base <= at);
        if let Some((base, section)) = sections[..end].last()
            && at - base < section.size
            && seen.insert(&section.name)
        {
            groups[section.region as usize].push(&section.name);
        }
    }
    writeln!(output, "OVERWRITE_SECTIONS {{")?;
    for region in Region::ALL {
        let entries = &groups[region as usize];
        if entries.is_empty() {
            return Err(io::Error::other(format!(
                "no profile for {}",
                region.name()
            )));
        }
        let name = region.name();
        writeln!(output, "{name} : {{ *(")?;
        for entry in entries {
            writeln!(output, "{entry}")?;
        }
        writeln!(output, ") *({name} {name}.*) }}")?;
    }
    writeln!(output, "}}")
}

fn main() -> io::Result<()> {
    let path = env::args_os()
        .nth(1)
        .ok_or_else(|| io::Error::other("usage: data-order LINK_MAP < TRACE"))?;
    order(
        BufReader::new(File::open(path)?),
        io::stdin().lock(),
        io::stdout().lock(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_touch_within_each_region() {
        let map =
            b"10 10 4 1 a:(.rodata.a)\n20 20 c 1 b:(.rodata.b)\n30 30 8 8 c:(.data.rel.ro.c)\n";
        let trace = b"I  10,1\n L 14,1\n L 30,1\n L 2b,1\n M 11,1\n L 20,1\n";
        let mut script = Vec::new();
        order(&map[..], &trace[..], &mut script).unwrap();
        let text = String::from_utf8(script).unwrap();
        assert!(text.contains("*(\n.rodata.b\n.rodata.a\n)"));
        assert!(text.contains(".data.rel.ro : { *(\n.data.rel.ro.c\n)"));
    }

    #[test]
    fn ignore_merged_pools_and_unsafe_selectors() {
        for source in [
            "<internal>:(.rodata.cst8)",
            "a:(.rodata.*)",
            "a:(.data.mutable)",
            "a:(.text.x)",
        ] {
            assert!(input(&format!("10 10 8 1 {source}")).is_none());
        }
        assert!(order(io::empty(), io::empty(), io::sink()).is_err());
    }
}
