//! Specialize the trained layout to this link's live inputs. LLD scans every
//! section for each selector group, even for groups with no surviving member.
#[path = "quench-symbols/src/immutable.rs"]
mod immutable;

use immutable::{map_input, Entry, Region};
use std::{
    collections::HashSet,
    env, fs,
    io::{self, BufRead},
};

/// The build script is already an executable for the host running the linker.
pub fn project_if_requested() {
    let mut args = env::args_os().skip(1);
    if args.next().as_deref() != Some("--project-layout".as_ref()) {
        return;
    }
    let script = fs::read_to_string(args.next().unwrap()).expect("read trained layout");
    let reduced = project(&script, io::stdin().lock()).expect("read LLD map");
    print!("{}", reduced.as_deref().unwrap_or(&script));
    std::process::exit(0);
}

// Keep both a literal and its promotion if they share a stem. The linker
// still performs the original match within the surviving group.
fn stem(entry: Entry<'_>) -> Option<&str> {
    match entry {
        Entry::Exact(name) | Entry::Promoted(name) => Some(name),
        Entry::Boundary(_) => None,
    }
}

fn project(script: &str, mut map: impl BufRead) -> io::Result<Option<String>> {
    let mut absent: HashSet<_> = script
        .lines()
        .filter_map(Entry::profile)
        .filter_map(|(_, entry)| stem(entry))
        .collect();
    let mut row = Vec::new();
    let mut observed = false;
    while map.read_until(b'\n', &mut row)? != 0 {
        // An archive path can contain non-UTF8 bytes. Selector names are ASCII.
        let line = String::from_utf8_lossy(&row);
        if let Some((_, name)) = map_input(line.trim_end()) {
            observed |= absent.remove(name);
            for (at, _) in name.match_indices(".llvm.") {
                observed |= absent.remove(&name[..at]);
            }
        }
        row.clear();
    }
    Ok(if observed {
        reduce(script, &absent)
    } else {
        None
    })
}

/// Accept only the trainer's groups. Keep their boundaries because LLD
/// preserves input order within a group, regardless of selector order.
fn reduce(script: &str, absent: &HashSet<&str>) -> Option<String> {
    let mut out = String::new();
    let mut remaining = script;
    for region in Region::ALL {
        let name = region.name();
        let (header, body) = remaining.split_once(&format!("{name} : {{ *(\n"))?;
        let (groups, tail) = body.split_once(&format!(") *({name} {name}.*) }}\n"))?;
        out.push_str(header);
        out.push_str(&format!("{name} : {{ *("));
        let marker = format!("/* standalone {name} */");
        for group in groups.split(") *(\n") {
            let start = out.len();
            for line in group.lines() {
                let entry = if line == marker {
                    Entry::Boundary(line)
                } else {
                    Entry::profile(line)?.1
                };
                if stem(entry).is_some_and(|name| !absent.contains(name)) {
                    out.push('\n');
                    out.push_str(line);
                }
            }
            if out.len() != start {
                out.push_str("\n) *(");
            }
        }
        out.push_str(&format!("{name} {name}.*) }}\n"));
        remaining = tail;
    }
    out.push_str(remaining);
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCRIPT: &str = "OVERWRITE_SECTIONS {
.data.rel.ro : { *(
.data.rel.ro.dead
) *(.data.rel.ro .data.rel.ro.*) }
.rodata : { *(
.rodata.a
.rodata.b
) *(
.rodata.dead
/* standalone .rodata */
) *(
.rodata.c.llvm.*
) *(.rodata .rodata.*) }
}
";
    const MAP: &[u8] =
        b"10 10 4 4 a:(.rodata.c.llvm.27)\n20 20 4 4 \xff:(.rodata.b)\n30 30 4 4 b:(.rodata.a)\n";

    #[test]
    fn keep_group_boundaries_and_drop_empty_groups_and_regions() {
        let output = project(SCRIPT, MAP).unwrap().unwrap();
        assert!(output.contains(".data.rel.ro : { *(.data.rel.ro .data.rel.ro.*) }"));
        assert!(output.contains(".rodata.a\n.rodata.b\n) *(\n.rodata.c.llvm.*\n"));
        assert!(!output.contains("dead"));
    }

    #[test]
    fn preserve_unknown_layouts_or_maps() {
        assert!(project(SCRIPT, &b"not a map"[..]).unwrap().is_none());
        let glob = SCRIPT.replace(".rodata.dead", ".rodata.a*");
        assert!(project(&glob, MAP).unwrap().is_none());
    }
}
