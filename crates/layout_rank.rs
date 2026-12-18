//! Rank the constant input sections by the hot code that reaches them. A hot function's rank is
//! its position in the trained order. A relocation from hot code to a constant section gives that
//! section the function's rank, and a constant pointer from a ranked section passes it on, one
//! step deeper.
use super::layout_elf::{
    Rela, Section, Symbol, R_X86_64_GOTPCREL, R_X86_64_GOTPCRELX, R_X86_64_PC32, R_X86_64_PC64,
    R_X86_64_PLT32, R_X86_64_REX_GOTPCRELX, SHN_LORESERVE, STT_SECTION,
};
use super::{containing, Input, Region};
use std::{cmp::Reverse, collections::{BinaryHeap, HashMap}};

/// A constant section's position: the hot rank of its earliest hot reader, then how many
/// constant pointers it is removed from that reader. Derived order compares the rank first.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct Rank {
    pub(super) hot: u64,
    pub(super) depth: u32,
}

impl Rank {
    fn referenced(self) -> Self {
        Self {
            hot: self.hot,
            depth: self.depth + 1,
        }
    }
}

/// The hot order's names, each with its position. A name listed twice keeps its first place.
pub fn hot_ranks(order: &str) -> HashMap<&str, u64> {
    let mut rank = HashMap::new();
    for name in order.lines().filter(|line| !line.is_empty()) {
        let next = rank.len() as u64;
        rank.entry(name).or_insert(next);
    }
    rank
}

fn is_defined(symbol: &Symbol) -> bool {
    symbol.shndx != 0 && symbol.shndx < SHN_LORESERVE
}

/// The hot rank of each code input section, from the hot symbols that start in it.
pub fn code_ranks(inputs: &[Input], symbols: &[Symbol], hot: &HashMap<&str, u64>) -> Vec<Option<u64>> {
    let mut rank = vec![None; inputs.len()];
    for symbol in symbols.iter().filter(|symbol| is_defined(symbol)) {
        let (Some(&position), Some(index)) =
            (hot.get(symbol.name.as_str()), containing(inputs, symbol.value))
        else {
            continue;
        };
        if inputs[index].name.starts_with(".text") {
            rank[index] = Some(rank[index].map_or(position, |old: u64| old.min(position)));
        }
    }
    rank
}

/// The displacement field's size. A PC-relative addend is the referenced address minus the
/// field's own address, so the referenced address is the symbol plus the addend plus this size.
const DISPLACEMENT_BYTES: u64 = 4;

const PC_RELATIVE: [u32; 6] = [
    R_X86_64_PC32,
    R_X86_64_PLT32,
    R_X86_64_PC64,
    R_X86_64_GOTPCREL,
    R_X86_64_GOTPCRELX,
    R_X86_64_REX_GOTPCRELX,
];

/// The address a relocation refers to: the symbol's value (a section symbol names its
/// section's address) plus the addend, corrected for PC-relative fields. A relocation without
/// a symbol is absolute.
fn target(rela: &Rela, symbols: &[Symbol], sections: &[Section]) -> Option<u64> {
    let base = if rela.symbol == 0 {
        0
    } else {
        let symbol = symbols.get(rela.symbol as usize)?;
        if !is_defined(symbol) {
            return None;
        }
        if symbol.kind == STT_SECTION {
            sections.get(symbol.shndx as usize)?.addr
        } else {
            symbol.value
        }
    };
    let address = base.wrapping_add(rela.addend as u64);
    if PC_RELATIVE.contains(&rela.kind) {
        Some(address.wrapping_add(DISPLACEMENT_BYTES))
    } else {
        Some(address)
    }
}

/// Each relocation as (referencing input, referenced input).
pub fn references(
    inputs: &[Input],
    relocations: &[Rela],
    symbols: &[Symbol],
    sections: &[Section],
) -> Vec<(usize, usize)> {
    relocations
        .iter()
        .filter_map(|rela| {
            let from = containing(inputs, rela.offset)?;
            let to = containing(inputs, target(rela, symbols, sections)?)?;
            Some((from, to))
        })
        .collect()
}

/// The rank of each constant input section: a hot code reference gives depth 0, and a constant
/// reference from a ranked constant section gives one more step. Dijkstra order settles the
/// minimum, so each section is visited once per improvement and the walk always ends.
pub fn constant_ranks(
    inputs: &[Input],
    code: &[Option<u64>],
    edges: &[(usize, usize)],
) -> Vec<Option<Rank>> {
    let mut rank: Vec<Option<Rank>> = vec![None; inputs.len()];
    let mut pointed_to: Vec<Vec<usize>> = vec![Vec::new(); inputs.len()];
    let mut heap = BinaryHeap::new();
    for &(from, to) in edges {
        if Region::of(inputs[to].name).is_none() {
            continue;
        }
        if let Some(hot) = code[from] {
            lower(&mut rank, &mut heap, to, Rank { hot, depth: 0 });
        } else if Region::of(inputs[from].name).is_some() {
            pointed_to[from].push(to);
        }
    }
    while let Some(Reverse((here, index))) = heap.pop() {
        if rank[index] != Some(here) {
            continue;
        }
        for &to in &pointed_to[index] {
            lower(&mut rank, &mut heap, to, here.referenced());
        }
    }
    rank
}

fn lower(
    rank: &mut [Option<Rank>],
    heap: &mut BinaryHeap<Reverse<(Rank, usize)>>,
    index: usize,
    candidate: Rank,
) {
    if rank[index].is_none_or(|old| candidate < old) {
        rank[index] = Some(candidate);
        heap.push(Reverse((candidate, index)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::layout_elf::STT_FUNC;

    const R_X86_64_64: u32 = 1;

    /// Code at 0x100, a read-only table at 0x200 and a relocated pointer table at 0x210.
    fn inputs() -> Vec<Input<'static>> {
        vec![
            Input { start: 0x100, size: 0x20, name: ".text.hot", early_owner: None },
            Input { start: 0x200, size: 8, name: ".rodata..Lanon.1.0", early_owner: None },
            Input { start: 0x210, size: 8, name: ".data.rel.ro..Lanon.2.0", early_owner: None },
        ]
    }

    fn sections() -> [Section; 2] {
        let section = |addr| Section {
            name: String::new(),
            kind: 1,
            flags: 0,
            addr,
            offset: 0,
            size: 0,
            link: 0,
            info: 0,
            entsize: 0,
        };
        [section(0), section(0x200)]
    }

    fn symbols() -> [Symbol; 3] {
        [
            Symbol { name: String::new(), kind: 0, shndx: 0, value: 0 },
            Symbol { name: "f".into(), kind: STT_FUNC, shndx: 1, value: 0x100 },
            Symbol { name: String::new(), kind: STT_SECTION, shndx: 1, value: 0 },
        ]
    }

    #[test]
    fn hot_order_keeps_first_position() {
        let hot = hot_ranks("f\ng\nf\n");
        assert_eq!((hot["f"], hot["g"]), (0, 1));
    }

    #[test]
    fn target_follows_symbols_and_addends() {
        let (sections, symbols) = (sections(), symbols());
        let rela = |symbol, kind, addend| Rela { offset: 0x104, symbol, kind, addend };
        assert_eq!(target(&rela(1, R_X86_64_64, 4), &symbols, &sections), Some(0x104));
        assert_eq!(target(&rela(2, R_X86_64_PC32, -4), &symbols, &sections), Some(0x200));
        assert_eq!(target(&rela(2, R_X86_64_64, 8), &symbols, &sections), Some(0x208));
        assert_eq!(target(&rela(0, R_X86_64_64, 0x300), &symbols, &sections), Some(0x300));
    }

    #[test]
    fn constant_ranks_follow_pointers_from_hot_code() {
        let inputs = inputs();
        let (code, string, table) = (0, 1, 2);
        let mut hot_code = vec![None; inputs.len()];
        hot_code[code] = Some(7);
        let ranks = constant_ranks(&inputs, &hot_code, &[(code, table), (table, string)]);
        assert_eq!(ranks[table], Some(Rank { hot: 7, depth: 0 }));
        assert_eq!(ranks[string], Some(Rank { hot: 7, depth: 1 }));
        assert_eq!(ranks[code], None);
    }

    #[test]
    fn a_shallower_reference_wins_over_a_deeper_chain() {
        let inputs = inputs();
        let (code, string, table) = (0, 1, 2);
        let mut hot_code = vec![None; inputs.len()];
        hot_code[code] = Some(3);
        let edges = [(table, string), (code, string), (code, table)];
        let ranks = constant_ranks(&inputs, &hot_code, &edges);
        assert_eq!(ranks[string], Some(Rank { hot: 3, depth: 0 }));
    }
}
