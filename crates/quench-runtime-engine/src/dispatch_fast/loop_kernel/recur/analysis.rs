//! The dataflow questions a kernel's shape poses to its recurrence passes: whether a node's column
//! is read later (`read_later`), which nodes feed no recurrence (`feeds_none`), and which operands
//! hold the recurrence or a value computed from it (`recurrent`).
use super::*;
use quench_runtime::bitset::BitSet;

/// Whether node `id`'s whole column is read: by a store or a side node.
pub(super) fn read_as_column(shape: &Shape, side: &[u16], id: u16) -> bool {
    let read = Arg::Col(id);
    shape
        .stores
        .iter()
        .any(|store| matches!(store.value, super::super::shape::StoreValue::Number(arg) if arg == read))
        || side.iter().any(|&n| {
            shape.nodes[usize::from(n)].a == read || shape.nodes[usize::from(n)].b == read
        })
}

/// Whether node `id`'s column is read by a store, a side node or a written register's final
/// value.
pub(crate) fn read_later(shape: &Shape, side: &[u16], id: u16) -> bool {
    read_as_column(shape, side, id) || temp_read(shape, id).is_some()
}

/// `id` where a written register's final value reads its column, else none.
pub(super) fn temp_read(shape: &Shape, id: u16) -> Option<u16> {
    shape
        .temps
        .iter()
        .any(|&(_, arg)| arg == Arg::Col(id))
        .then_some(id)
}

/// The nodes of the scalar pass that no recurrence's next value reads, directly or through
/// other nodes, and that read no recurrence directly: they run as columns after the pass.
pub(super) fn feeds_none(shape: &Shape) -> Vec<u16> {
    let needed = recurrence_inputs(shape);
    let mut side: Vec<u16> = Vec::new();
    for &id in &shape.seq {
        let node = shape.nodes[usize::from(id)];
        let column = |arg: Arg| match arg {
            Arg::Phi(_) => false,
            Arg::Col(m) => {
                !shape.nodes[usize::from(m)].seq
                    || needed.contains(usize::from(m))
                    || side.contains(&m)
            }
            _ => true,
        };
        if !needed.contains(usize::from(id)) && column(node.a) && column(node.b) {
            side.push(id);
        }
    }
    side
}

/// Which nodes a recurrence's next value reads, directly or through other sequential nodes
/// (`feeds_none`).
fn recurrence_inputs(shape: &Shape) -> BitSet {
    let mut needed = BitSet::new(shape.nodes.len());
    let mut work: Vec<u16> = shape
        .phis
        .iter()
        .map(|&(_, arg)| arg)
        .chain(shape.bailouts.iter().flat_map(|b| [b.a, b.b]))
        .filter_map(|arg| if let Arg::Col(n) = arg { Some(n) } else { None })
        .collect();
    while let Some(n) = work.pop() {
        let node = shape.nodes[usize::from(n)];
        if !node.seq || !needed.insert(usize::from(n)) {
            continue;
        }
        work.extend(
            [node.a, node.b]
                .into_iter()
                .filter_map(|arg| if let Arg::Col(m) = arg { Some(m) } else { None }),
        );
    }
    needed
}

/// Whether `arg` is the recurrence or a value computed from it this iteration.
pub(super) fn recurrent(shape: &Shape, arg: Arg) -> bool {
    match arg {
        Arg::Phi(_) => true,
        Arg::Col(n) => shape.nodes[usize::from(n)].seq,
        _ => false,
    }
}
