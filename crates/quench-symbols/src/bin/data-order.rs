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
#[derive(Clone, Copy, PartialEq, Eq)]
enum Region {
    Relocated,
    Constant,
}

impl Region {
    // Claim RELRO before the longer constant list, so lld can skip those inputs.
    const ALL: [Self; 2] = [Self::Relocated, Self::Constant];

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
    extra: &str,
    output: impl Write,
) -> io::Result<()> {
    let sections = read_sections(map)?;
    let boundaries = Region::ALL.map(|region| format!("/* standalone {} */", region.name()));
    let mut groups = Region::ALL.map(|_| Vec::<&str>::new());
    let mut seen = BTreeSet::new();
    if !prefix.is_empty() {
        seed_prefix(prefix, &boundaries, &mut groups, &mut seen)?;
    }
    let mut observed = Region::ALL.map(|_| false);
    observe_trace(trace, &sections, &mut groups, &mut seen, &mut observed)?;
    append_extra(extra, &mut groups, &mut seen);
    write_script(output, &groups, &observed)
}

/// Appends exact immutable input selectors from an independently trained script.
fn append_extra<'a>(extra: &'a str, groups: &mut [Vec<&'a str>], seen: &mut BTreeSet<&'a str>) {
    for name in extra.lines() {
        if let Some(region) = selector(name)
            && seen.insert(name)
        {
            groups[region as usize].push(name);
        }
    }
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

/// A composite script may be reused as the prefix of a standalone refresh.
/// Only the combined binary's part survives, in the original order.
fn seed_prefix<'a>(
    prefix: &'a str,
    boundaries: &'a [String],
    groups: &mut [Vec<&'a str>],
    seen: &mut BTreeSet<&'a str>,
) -> io::Result<()> {
    let mut marked = 0;
    for region in Region::ALL {
        let end = &boundaries[region as usize];
        for name in prefix.lines() {
            if name == end {
                marked += 1;
                break;
            }
            if let Some(found) = selector(name)
                && found == region
                && seen.insert(name)
            {
                groups[region as usize].push(name);
            }
        }
        groups[region as usize].push(end);
    }
    if marked != 0 && marked != Region::ALL.len() {
        return Err(io::Error::other("incomplete data layout prefix"));
    }
    Ok(())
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

// lld keeps input order within a wildcard. Bound that reordering without a
// separate scan of the input sections for every constant.
const SELECTORS_PER_GROUP: usize = 16;

fn write_selectors(mut output: impl Write, entries: &[&str]) -> io::Result<()> {
    let mut used = 0;
    for entry in entries {
        // The standalone boundary is a comment, even at the end of a full group.
        if entry.starts_with('.') {
            if used == SELECTORS_PER_GROUP {
                writeln!(output, ") *(")?;
                used = 0;
            }
            used += 1;
        }
        writeln!(output, "{entry}")?;
    }
    Ok(())
}

/// Writes the OVERWRITE_SECTIONS script, failing on a region the trace never touched.
fn write_script(mut output: impl Write, groups: &[Vec<&str>], observed: &[bool]) -> io::Result<()> {
    writeln!(output, "OVERWRITE_SECTIONS {{")?;
    // lld skips assigned inputs before testing the data selectors. Claim code
    // first and keep the executable sections in their default relative order.
    writeln!(output, ".text : {{ *(.text .text.*) }}")?;
    for name in [".init", ".fini", ".plt"] {
        writeln!(output, "{name} : {{ *({name}) }}")?;
    }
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
        write_selectors(&mut output, entries)?;
        writeln!(output, ") *({name} {name}.*) }}")?;
    }
    writeln!(output, "}}")
}

fn main() -> io::Result<()> {
    let mut args = env::args_os().skip(1);
    let usage = || io::Error::other("usage: data-order LINK_MAP [PREFIX.ld [EXTRA.ld]] < TRACE");
    let path = args.next().ok_or_else(usage)?;
    let mut script = || {
        args.next()
            .map(std::fs::read_to_string)
            .transpose()
            .map(Option::unwrap_or_default)
    };
    let (prefix, extra) = (script()?, script()?);
    if args.next().is_some() {
        return Err(usage());
    }
    order(
        BufReader::new(File::open(path)?),
        io::stdin().lock(),
        &prefix,
        &extra,
        io::stdout().lock(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_full_group_ends_only_when_another_selector_follows() {
        let mut entries = vec![".rodata.first"; SELECTORS_PER_GROUP];
        entries.push("/* standalone .rodata */");
        let render = |entries: &[&str]| {
            let mut output = Vec::new();
            write_selectors(&mut output, entries).unwrap();
            String::from_utf8(output).unwrap()
        };
        let prefix = render(&entries);
        assert!(!prefix.contains(") *("));
        entries.push(".rodata.next");
        assert_eq!(render(&entries), format!("{prefix}) *(\n.rodata.next\n"));
    }

    #[test]
    fn first_touch_within_each_region() {
        let map =
            b"10 10 4 1 a:(.rodata.a)\n20 20 c 1 b:(.rodata.b)\n30 30 8 8 c:(.data.rel.ro.c)\n";
        let trace = b"I  10,1\n L 14,1\n L 30,1\n L 2b,1\n M 11,1\n L 20,1\n";
        let mut script = Vec::new();
        order(&map[..], &trace[..], "", "", &mut script).unwrap();
        let text = String::from_utf8(script).unwrap();
        let sections: Vec<_> = text
            .lines()
            .filter_map(|line| line.split_once(" : ").map(|(name, _)| name))
            .collect();
        assert_eq!(
            sections,
            [".text", ".init", ".fini", ".plt", ".data.rel.ro", ".rodata"]
        );
        assert!(text.contains("*(\n.rodata.b\n.rodata.a\n)"));
        assert!(text.contains(".data.rel.ro : { *(\n.data.rel.ro.c\n)"));
    }

    #[test]
    fn combine_by_section_without_replaying_addresses_or_script_directives() {
        let map = b"10 10 4 1 a:(.rodata.a)\n20 20 4 1 b:(.data.rel.ro.b)\n";
        let trace = b" L 10,1\n L 20,1\n";
        let prefix = ".rodata.first\n.rodata.*\n.data.mutable\n.data.rel.ro.b\n";
        let mut script = Vec::new();
        order(&map[..], &trace[..], prefix, "", &mut script).unwrap();
        let text = String::from_utf8(script).unwrap();
        assert!(text.contains("*(\n.rodata.first\n/* standalone .rodata */\n.rodata.a\n)"));
        assert_eq!(text.matches(".data.rel.ro.b").count(), 1);
        assert!(!text.contains(".data.mutable"));
    }

    #[test]
    fn append_extra_exact_selectors_after_trace_and_deduplicate() {
        let map = b"10 10 4 1 a:(.rodata.a)\n20 20 4 1 b:(.data.rel.ro.b)\n";
        let trace = b" L 10,1\n L 20,1\n";
        let extra = ".rodata.extra\n.data.rel.ro.b\n.rodata.*\n.data.mutable\n/* comment */\n";
        let mut out = Vec::new();
        order(map.as_slice(), trace.as_slice(), "", extra, &mut out).unwrap();
        let text = String::from_utf8(out).unwrap();
        assert!(text.contains("*(\n.data.rel.ro.b\n)"));
        assert!(text.contains("*(\n.rodata.a\n.rodata.extra\n)"));
        assert_eq!(text.matches(".data.rel.ro.b").count(), 1);
        assert!(!text.lines().any(|line| line == ".rodata.*"));
        assert!(!text.contains(".data.mutable"));
    }

    #[test]
    fn refreshing_replaces_only_the_standalone_tail() {
        let trace = b" L 10,1\n L 20,1\n";
        let render = |name: &str, prefix: &str| {
            let map = format!("10 10 4 1 a:(.rodata.{name})\n20 20 4 1 b:(.data.rel.ro.{name})\n");
            let mut out = Vec::new();
            order(map.as_bytes(), &trace[..], prefix, "", &mut out).unwrap();
            String::from_utf8(out).unwrap()
        };
        let combined = render("both", "");
        let first = render("old", &combined);
        let updated = render("new", &first);
        assert_eq!(updated, render("new", &combined));
        assert_eq!(updated, render("new", &updated));
        assert_eq!(updated.matches(".both").count(), 2);
        assert_eq!(updated.matches(".new").count(), 2);
        assert!(!updated.contains(".old"));
    }

    #[test]
    fn incomplete_prefix_does_not_publish_a_mixed_layout() {
        let map = b"10 10 4 1 a:(.rodata.a)\n20 20 4 1 b:(.data.rel.ro.b)\n";
        let mut out = Vec::new();
        let trace = b" L 10,1\n L 20,1\n";
        assert!(
            order(
                &map[..],
                &trace[..],
                "/* standalone .rodata */",
                "",
                &mut out
            )
            .is_err()
        );
        assert!(out.is_empty());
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
                "",
                io::sink()
            )
            .is_err()
        );
    }
}
