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

/// Accept only exact, immutable input sections, including when combining
/// profiles from binaries with different crate hashes and address spaces.
fn selector(name: &str) -> Option<Region> {
    if !name
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_'))
    {
        return None;
    }
    Region::ALL.into_iter().find(|r| {
        name.strip_prefix(r.name())
            .is_some_and(|s| s.starts_with('.'))
    })
}

/// lld map rows are VMA, LMA, size, alignment and archive(member):(section).
/// The linker's own merged string and constant pools have no input selector.
fn input(line: &str) -> Option<(u64, Section)> {
    let (prefix, name) = line.strip_suffix(')')?.rsplit_once(":(")?;
    if prefix.ends_with("<internal>") {
        return None;
    }
    let region = selector(name)?;
    let mut columns = prefix.split_ascii_whitespace();
    let start = quench_symbols::hex(columns.next()?)?;
    let size = quench_symbols::hex(columns.nth(1)?)?;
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
    quench_symbols::hex(access.split_once(',')?.0)
}

fn order(
    map: impl BufRead,
    trace: impl BufRead,
    prefix: &str,
    output: impl Write,
) -> io::Result<()> {
    let sections = read_sections(map)?;
    let mut groups = Region::ALL.map(|_| Vec::<&str>::new());
    let mut seen = BTreeSet::new();
    seed_prefix(prefix, &mut groups, &mut seen);
    let mut observed = Region::ALL.map(|_| false);
    observe_trace(trace, &sections, &mut groups, &mut seen, &mut observed)?;
    write_script(output, &groups, &observed)
}

/// The input sections of a link map, by base address.
fn read_sections(map: impl BufRead) -> io::Result<Vec<(u64, Section)>> {
    let mut sections = Vec::new();
    for row in map.lines() {
        if let Some((base, section)) = input(&row?) {
            sections.push((base, section));
        }
    }
    sections.sort_unstable_by_key(|&(base, _)| base);
    Ok(sections)
}

/// Seeds each region with the prefix's selected names, each name once.
fn seed_prefix<'a>(prefix: &'a str, groups: &mut [Vec<&'a str>], seen: &mut BTreeSet<&'a str>) {
    // A prefix is another link's order, never another link's addresses.
    for name in prefix.lines() {
        if let Some(region) = selector(name)
            && seen.insert(name)
        {
            groups[region as usize].push(name);
        }
    }
}

/// Adds the input section of each traced data access, once, to its region.
fn observe_trace<'a>(
    trace: impl BufRead,
    sections: &'a [(u64, Section)],
    groups: &mut [Vec<&'a str>],
    seen: &mut BTreeSet<&'a str>,
    observed: &mut [bool],
) -> io::Result<()> {
    for line in trace.lines() {
        let Some(at) = address(&line?) else { continue };
        let end = sections.partition_point(|&(base, _)| base <= at);
        if let Some((base, section)) = sections[..end].last()
            && at - base < section.size
        {
            let index = section.region as usize;
            observed[index] = true;
            if seen.insert(&section.name) {
                groups[index].push(&section.name);
            }
        }
    }
    Ok(())
}

/// Writes the OVERWRITE_SECTIONS script, failing on a region the trace never touched.
fn write_script(mut output: impl Write, groups: &[Vec<&str>], observed: &[bool]) -> io::Result<()> {
    writeln!(output, "OVERWRITE_SECTIONS {{")?;
    for region in Region::ALL {
        let entries = &groups[region as usize];
        if !observed[region as usize] {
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
    let mut args = env::args_os().skip(1);
    let path = args
        .next()
        .ok_or_else(|| io::Error::other("usage: data-order LINK_MAP [PREFIX.ld] < TRACE"))?;
    order(
        BufReader::new(File::open(path)?),
        io::stdin().lock(),
        &args
            .next()
            .map(std::fs::read_to_string)
            .transpose()?
            .unwrap_or_default(),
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
        order(&map[..], &trace[..], "", &mut script).unwrap();
        let text = String::from_utf8(script).unwrap();
        assert!(text.contains("*(\n.rodata.b\n.rodata.a\n)"));
        assert!(text.contains(".data.rel.ro : { *(\n.data.rel.ro.c\n)"));
    }

    #[test]
    fn combine_by_section_without_replaying_addresses_or_script_directives() {
        let map = b"10 10 4 1 a:(.rodata.a)\n20 20 4 1 b:(.data.rel.ro.b)\n";
        let trace = b" L 10,1\n L 20,1\n";
        let prefix = ".rodata.first\n.rodata.*\n.data.mutable\n.data.rel.ro.b\n";
        let mut script = Vec::new();
        order(&map[..], &trace[..], prefix, &mut script).unwrap();
        let text = String::from_utf8(script).unwrap();
        assert!(text.contains("*(\n.rodata.first\n.rodata.a\n)"));
        assert_eq!(text.matches(".data.rel.ro.b").count(), 1);
        assert!(!text.contains(".data.mutable"));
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
        assert!(
            order(
                io::empty(),
                io::empty(),
                ".rodata.a\n.data.rel.ro.c",
                io::sink()
            )
            .is_err()
        );
    }
}
