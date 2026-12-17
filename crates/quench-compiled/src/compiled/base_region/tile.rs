//! A pair of consecutive caller rows can share a stencil when its intermediate value
//! feeds one operand and dies at the end of the pair.
//!
//! A tile is one `Planned` at its first row's index followed by `skipped` rows (no code) for the
//! rest, so row indices, branch targets and `link`'s tables keep one entry per row. No branch may
//! enter a tile past its first row, its rows are consecutive instructions of the caller (a tile
//! never spans an inlined callee's rows), and a tile's exit is its first row: the stencil leaves
//! with nothing written but the pinned register between its rows (dead there, and shared with no
//! web live at that PC), so the interpreter runs the covered instructions from the first.

use super::function::skipped;
use super::*;
use quench_bjit::HOLES;
use quench_bjit::numeric::supernodes::{self, Key, NODES, Node, Operand, Supernode};
use quench_runtime::bitset::BitSet;

/// What a row is in the supernode vocabulary: none for a row that is a step (a call, a helper, a
/// leave), which no supernode names.
fn key_of(row: &Decoded) -> Option<Key> {
    row.step.is_none().then(|| {
        row.heap
            .map_or(Key::Number(row.kind as u8), |heap| Key::Heap(heap.code()))
    })
}

/// What the matcher asks of the block around a position.
pub struct Block<'a> {
    /// Indices of the rows some branch targets.
    pub targets: &'a BitSet,
    /// Whether the web a row `k` wrote is dead once row `k` has run, on every way out of it.
    pub dead_after: &'a dyn Fn(usize, Register) -> bool,
}

/// The operand of `consumer` that reads the value `producer` writes; none when neither or both do.
fn fed_operand(producer: &Decoded, consumer: &Decoded) -> Option<Operand> {
    let value = producer.dst?;
    let reads = |source: Option<Source>| source.and_then(register_of) == Some(value);
    match (reads(consumer.a), reads(consumer.b)) {
        (true, false) => Some(Operand::A),
        (false, true) => Some(Operand::B),
        _ => None,
    }
}

/// Resolve the static shape first. Only matching pairs need a proof of the live range.
#[quench_macros::test_visible]
fn match_at(rows: &[Decoded], at: usize, facts: &Block) -> Option<(&'static [usize], Operand)> {
    let producer = rows.get(at)?;
    let consumer = rows.get(at + 1)?;
    let candidates = supernodes::candidates([key_of(producer)?, key_of(consumer)?]);
    if candidates.is_empty() {
        return None;
    }
    dying_operand(producer, consumer, at, facts).map(|fed| (candidates, fed))
}

/// Only a single-use intermediate on an uninterrupted edge can disappear.
fn dying_operand(
    producer: &Decoded,
    consumer: &Decoded,
    at: usize,
    facts: &Block,
) -> Option<Operand> {
    if producer.target.is_some() || facts.targets.contains(at + 1) {
        return None;
    }
    let fed = fed_operand(producer, consumer)?;
    (facts.dead_after)(at + 1, producer.dst?).then_some(fed)
}

/// Whether `web` is live at none of `successors`.
#[quench_macros::test_visible]
fn live_nowhere(
    web: Register,
    successors: impl IntoIterator<Item = u32>,
    live_at: impl Fn(u32) -> Vec<usize>,
) -> bool {
    successors
        .into_iter()
        .all(|pc| !live_at(pc).contains(&web.index()))
}

/// Whether the web row `k` wrote is dead after it: live at neither its fall-through nor its branch target.
fn dead_after(layout: &Layout, decoded: &[Decoded], k: usize, web: Register) -> bool {
    let next = layout.span.header + k as u32 + 1;
    live_nowhere(web, std::iter::once(next).chain(decoded[k].target), |pc| {
        layout.webs.live_at(&layout.span, pc)
    })
}

/// The row indices a branch of the region targets.
fn branch_targets(layout: &Layout, decoded: &[Decoded]) -> BitSet {
    let inside = layout.span.header..=layout.span.backedge;
    let mut targets = BitSet::new(decoded.len());
    decoded
        .iter()
        .filter_map(|row| row.target)
        .filter(|pc| inside.contains(pc))
        .for_each(|pc| {
            targets.insert_growing((pc - layout.span.header) as usize);
        });
    targets
}

/// Whether the second row's node `node` meets the supernode's `feeds`: its fed operand (`fed`, in the
/// instruction's order) is among them, or the row is commutative and its other operand is. A planned
/// node is the library's canonical row (`numeric::library::canonical`), which orders a commutative
/// row's operands itself and carries their holes in that order (`plan::numbers`), and the supernode's
/// variants are those canonical rows for every feed (`supernode_rules::rows_of`): the node and its
/// holes are taken as planned, never exchanged.
#[quench_macros::test_visible]
fn meets_feeds(node: Node, fed: Operand, feeds: &[Operand]) -> bool {
    if feeds.contains(&fed) {
        return true;
    }
    let Node::Number((kind, ..)) = node else {
        return false;
    };
    supernodes::commutative(kind) && feeds.contains(&fed.other())
}

/// The tile's holes: each role from the first row where it reads through the role, else from the
/// second, both in their canonical rows' operand order. A library supernode's rows read through
/// disjoint roles (`supernode_rules::rows_of`), so no hole of the second row is lost.
#[quench_macros::test_visible]
fn joined(first: &Planned, second: &Planned, first_roles: u8) -> [u64; HOLES] {
    std::array::from_fn(|role| {
        if first_roles >> role & 1 == 1 {
            first.holes[role]
        } else {
            second.holes[role]
        }
    })
}

/// Whether a planned row is a single stencil with no rows, leaves, stops or owned values around it.
fn is_bare_row(row: &Planned) -> bool {
    row.pre.is_empty() && row.post.is_empty() && row.stop.is_none() && row.owned.is_empty()
}

/// The tile of the two planned rows at row `pc`, or `None` where the library has no stencil for
/// their places (a general row, an operand in a frame slot, a pin shared by the tile) or either is
/// more than a stencil (a chain, a leave, a row with rows before or after it).
#[quench_macros::test_visible]
fn fuse(
    pc: u32,
    first: &Planned,
    second: &Planned,
    fed: Operand,
    supernode: &Supernode,
) -> Option<Planned> {
    if !(is_bare_row(first) && is_bare_row(second)) {
        return None;
    }
    let (head, tail) = (first.node?, second.node?);
    if !meets_feeds(tail, fed, supernode.feeds) {
        return None;
    }
    let stencil = numeric::supernode_stencil([head, tail])?;
    let holes = joined(first, second, supernodes::roles(&head));
    let leaves = !first.exits.is_empty() || !second.exits.is_empty();
    Some(Planned {
        stencil,
        node: None,
        holes,
        branch: second.branch,
        exits: if leaves {
            vec![HoleKind::Pc(pc)]
        } else {
            Vec::new()
        },
        pre: Vec::new(),
        post: Vec::new(),
        stop: None,
        owned: Vec::new(),
        cold: false,
        symbolic: NO_SYMBOLS,
    })
}

/// Whether the `len` rows from `at` are consecutive instructions of the caller: the interpreter
/// resuming at the first runs the others.
fn caller_run(layout: &Layout, at: usize, len: usize) -> bool {
    let Some(Origin::Caller(first)) = layout.origins.get(at).copied() else {
        return false;
    };
    (0..len).all(|k| layout.origins.get(at + k) == Some(&Origin::Caller(first + k as u32)))
}

/// A bound index already reads its backing from the entry. The field
/// feeding its receiver is needed only for recovery if it dies here.
/// Keep the no-resume proof at the index and replay both rows on a miss.
fn elide_receiver(
    layout: &Layout,
    decoded: &[Decoded],
    singles: &mut [Planned],
    facts: &Block,
    at: usize,
) -> bool {
    let [first, second] = [&singles[at], &singles[at + 1]];
    if !matches!(second.node, Some(Node::Heap((code, true, ..))) if code == Heap::Index.code())
        || !matches!(first.node, Some(Node::Heap((code, false, ..))) if code == Heap::Field.code())
        || !layout.relies.contains(at + 1)
        || !caller_run(layout, at, 2)
        || !is_bare_row(first)
        || !is_bare_row(second)
        || first.branch.is_some()
        || second.branch.is_some()
        || dying_operand(&decoded[at], &decoded[at + 1], at, facts) != Some(Operand::A)
    {
        return false;
    }
    let [HoleKind::Pc(exit)] = singles[at + 1].exits.as_mut_slice() else {
        return false;
    };
    if *exit != (at + 1) as u32 {
        return false;
    }
    *exit = at as u32;
    singles[at] = skipped();
    true
}

/// The tile starting at row `at`.
fn tile_at(
    layout: &Layout,
    decoded: &[Decoded],
    singles: &[Planned],
    facts: &Block,
    at: usize,
) -> Option<Planned> {
    let (candidates, fed) = match_at(decoded, at, facts)?;
    if !caller_run(layout, at, NODES) {
        return None;
    }
    let [first, second] = [&singles[at], &singles[at + 1]];
    candidates.iter().find_map(|&index| {
        let tile = fuse(
            at as u32,
            first,
            second,
            fed,
            &supernodes::SUPERNODES[index],
        )?;
        // Price the straight-line path after the stitcher drops adjacent jumps.
        let hot = |row: &Planned| row.stencil.hot_bytes(|edge| edge == quench_bjit::NEXT);
        (hot(&tile) < hot(first) + hot(second)).then_some(tile)
    })
}

/// One plan per row. A tile keeps the first entry for recovery. An elided
/// receiver emits no code there and keeps the original consumer in place.
pub fn tiled(layout: &Layout, decoded: &[Decoded], mut singles: Vec<Planned>) -> Vec<Planned> {
    let targets = branch_targets(layout, decoded);
    let dead = |k: usize, web: Register| dead_after(layout, decoded, k, web);
    let facts = Block {
        targets: &targets,
        dead_after: &dead,
    };
    let mut at = 0;
    while at + NODES <= decoded.len() {
        if elide_receiver(layout, decoded, &mut singles, &facts, at) {
            at += 2;
        } else if let Some(tile) = tile_at(layout, decoded, &singles, &facts, at) {
            singles[at] = tile;
            singles[at + 1..at + NODES].fill_with(skipped);
            at += NODES;
        } else {
            at += 1;
        }
    }
    singles
}
