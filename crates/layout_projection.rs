//! Derive the constant-data layout from the code layout. A pre-link (`--print-map` and
//! `--emit-relocs`) gives every input section's address and every relocation. A constant
//! input section ranks by the earliest hot function that references it, and a constant section
//! that another constant section points to inherits that rank one step later. The output is an
//! OVERWRITE_SECTIONS script that lists the ranked input sections in rank order.
#[path = "layout_elf.rs"]
mod layout_elf;
#[path = "layout_rank.rs"]
mod rank;
#[path = "quench-symbols/src/hex.rs"]
mod hex;

use hex::hex;
use layout_elf::Elf;
use rank::{code_ranks, constant_ranks, hot_ranks, references, Rank};
use std::{
    collections::{HashMap, HashSet},
    env, fmt::Write, fs,
    io::{self, Read},
};

/// The build script is already an executable for the host running the linker.
pub fn project_if_requested() {
    let mut args = env::args_os().skip(1);
    if args.next().as_deref() != Some("--project-data".as_ref()) {
        return;
    }
    let order = fs::read_to_string(args.next().expect("hot function order")).expect("read order");
    let elf = fs::read(args.next().expect("pre-linked executable")).expect("read executable");
    let mut map = String::new();
    io::stdin().read_to_string(&mut map).expect("read LLD map");
    print!("{}", project(&map, &order, &elf).expect("project constant layout"));
    std::process::exit(0);
}

/// An input section of the output: its address range and its exact name.
#[derive(Debug, PartialEq, Eq)]
struct Input<'a> {
    start: u64,
    size: u64,
    name: &'a str,
}

/// The constant output sections whose input sections the projection orders.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Region {
    Relocated,
    Constant,
}

impl Region {
    /// Claim RELRO first, as the trained script did.
    const ALL: [Self; 2] = [Self::Relocated, Self::Constant];

    fn section(self) -> &'static str {
        match self {
            Self::Constant => ".rodata",
            Self::Relocated => ".data.rel.ro",
        }
    }

    fn of(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|region| name.starts_with(region.section()))
    }
}

fn project(map: &str, order: &str, elf_bytes: &[u8]) -> Result<String, String> {
    let mut inputs = map_inputs(map);
    inputs.sort_by_key(|input| input.start);
    let elf = Elf::parse(elf_bytes)?;
    let symbols = elf.symbols()?;
    let code = code_ranks(&inputs, &symbols, &hot_ranks(order));
    let edges = references(&inputs, &elf.relocations()?, &symbols, &elf.sections);
    let ranks = constant_ranks(&inputs, &code, &edges);
    Ok(script(&inputs, &ranks, &unique_names(&inputs)))
}

/// The input sections of an LLD map. Linker-generated pools have no selector, and a TLS
/// template's address aliases the section after it, so neither occupies its address.
fn map_inputs(map: &str) -> Vec<Input<'_>> {
    map.lines()
        .filter_map(map_row)
        .filter(|input| input.start != 0 && input.size != 0 && !input.name.starts_with(".tbss"))
        .collect()
}

/// An LLD map row: VMA, LMA and size in hex, alignment, then `archive(member):(section)`.
fn map_row(line: &str) -> Option<Input<'_>> {
    let (columns, name) = line.trim_end().strip_suffix(')')?.rsplit_once(":(")?;
    if columns.ends_with("<internal>") {
        return None;
    }
    let mut fields = columns.split_ascii_whitespace();
    let start = hex(fields.next()?)?;
    let _load_address = fields.next()?;
    let size = hex(fields.next()?)?;
    Some(Input { start, size, name })
}

/// The input whose range contains `address`, from inputs sorted by start.
fn containing(inputs: &[Input], address: u64) -> Option<usize> {
    let index = inputs.partition_point(|input| input.start <= address).checked_sub(1)?;
    (address < inputs[index].start + inputs[index].size).then_some(index)
}

/// The names that occur once in the map. A name shared by many objects (`.rodata.str1.1`,
/// `.rodata.cst16`) names a merged pool, so it stays with the catch-all.
fn unique_names<'a>(inputs: &[Input<'a>]) -> HashSet<&'a str> {
    let mut count: HashMap<&str, usize> = HashMap::new();
    for input in inputs {
        *count.entry(input.name).or_default() += 1;
    }
    count
        .into_iter()
        .filter(|&(_, occurrences)| occurrences == 1)
        .map(|(name, _)| name)
        .collect()
}

/// A name a script can spell as a literal pattern: no glob or quoting characters.
fn literal(name: &str) -> bool {
    name.bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'$'))
}

const HEADER: &str = "OVERWRITE_SECTIONS {
.text : { *(.text .text.*) }
.init : { *(.init) }
.fini : { *(.fini) }
.plt : { *(.plt) }
";

/// The script: each constant region lists its ranked unique input sections in rank order, then
/// the catch-all that places everything else as before.
fn script(inputs: &[Input], ranks: &[Option<Rank>], unique: &HashSet<&str>) -> String {
    let mut ranked: Vec<usize> = (0..inputs.len())
        .filter(|&index| {
            let name = inputs[index].name;
            ranks[index].is_some()
                && Region::of(name).is_some()
                && unique.contains(name)
                && literal(name)
        })
        .collect();
    ranked.sort_by_key(|&index| (ranks[index], inputs[index].start));
    let mut out = String::from(HEADER);
    for region in Region::ALL {
        let names: Vec<&str> = ranked
            .iter()
            .filter(|&&index| Region::of(inputs[index].name) == Some(region))
            .map(|&index| inputs[index].name)
            .collect();
        push_region(&mut out, region.section(), &names);
    }
    out.push_str("}\n");
    out
}

fn push_region(out: &mut String, section: &str, names: &[&str]) {
    write!(out, "{section} : {{ ").expect("write to string");
    if !names.is_empty() {
        out.push_str("*(\n");
        for name in names {
            writeln!(out, "{name}").expect("write to string");
        }
        out.push_str(") ");
    }
    writeln!(out, "*({section} {section}.*) }}").expect("write to string");
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAP: &str = "
     100     100        20     4 a.o:(.text.hot)
     200     200         8     1 a.o:(.rodata..Lanon.1.0)
     210     210         8     1 b.o:(.data.rel.ro..Lanon.2.0)
     220     220         8     1 b.o:(.rodata.str1.1)
     230     230         8     1 c.o:(.rodata.str1.1)
     240     240         8     1 <internal>:(.rodata.cst16)
     250     250         0     1 d.o:(.rodata.empty)
   ffff    ffff         4     1 e.o:(.tbss.tls)
";

    #[test]
    fn map_rows_keep_sized_selected_inputs() {
        let inputs = map_inputs(MAP);
        let names: Vec<_> = inputs.iter().map(|input| input.name).collect();
        assert_eq!(names, [".text.hot", ".rodata..Lanon.1.0", ".data.rel.ro..Lanon.2.0", ".rodata.str1.1", ".rodata.str1.1"]);
        assert_eq!(inputs[0], Input { start: 0x100, size: 0x20, name: ".text.hot" });
    }

    #[test]
    fn containment_finds_the_section_holding_an_address() {
        let inputs = map_inputs(MAP);
        assert_eq!(containing(&inputs, 0x104).map(|i| inputs[i].name), Some(".text.hot"));
        assert_eq!(containing(&inputs, 0x120), None);
        assert_eq!(containing(&inputs, 0x0), None);
    }

    #[test]
    fn script_lists_unique_ranked_sections_and_keeps_the_catch_all() {
        let inputs = map_inputs(MAP);
        let index = |name: &str| inputs.iter().position(|input| input.name == name).unwrap();
        let mut ranks = vec![None; inputs.len()];
        ranks[index(".rodata..Lanon.1.0")] = Some(Rank { hot: 0, depth: 0 });
        ranks[index(".data.rel.ro..Lanon.2.0")] = Some(Rank { hot: 1, depth: 0 });
        ranks[index(".rodata.str1.1")] = Some(Rank { hot: 0, depth: 0 });
        let out = script(&inputs, &ranks, &unique_names(&inputs));
        assert!(out.starts_with("OVERWRITE_SECTIONS {\n.text : { *(.text .text.*) }"));
        assert!(out.contains(".data.rel.ro : { *(\n.data.rel.ro..Lanon.2.0\n) *(.data.rel.ro .data.rel.ro.*) }"));
        assert!(out.contains(".rodata : { *(\n.rodata..Lanon.1.0\n) *(.rodata .rodata.*) }"));
        assert!(!out.contains("str1"));
    }
}
