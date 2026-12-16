//! Project a control-flow graph directly into the rows the worklist reads.
//! No temporary edge triples. Parallel edges keep their enumeration order.
use super::super::fold::Cfg;
use super::ControlEdge;

pub(in crate::bytecode) struct Csr<K> {
    starts: Vec<usize>,
    targets: Vec<usize>,
    kinds: Vec<K>,
}

impl<K> Csr<K> {
    /// Project each source row once. A caller that only needs targets projects
    /// the kind to (), so even a graph with handlers needs no kind storage.
    pub(in crate::bytecode) fn forward(
        graph: &(impl Cfg + ?Sized),
        nodes: usize,
        project: impl Fn(ControlEdge) -> K,
    ) -> Self {
        let mut starts = Vec::with_capacity(nodes + 1);
        let mut targets = Vec::with_capacity(nodes);
        let mut kinds = Vec::with_capacity(nodes);
        for pc in 0..graph.count() {
            starts.push(targets.len());
            graph.successors(pc, &mut |target, kind| {
                if target < nodes {
                    targets.push(target);
                    kinds.push(project(kind));
                }
            });
        }
        starts.resize(nodes + 1, targets.len());
        Self {
            starts,
            targets,
            kinds,
        }
    }

    pub(in crate::bytecode) fn nodes(&self) -> usize {
        self.starts.len() - 1
    }

    pub(in crate::bytecode) fn of(&self, node: usize) -> &[usize] {
        &self.targets[self.starts[node]..self.starts[node + 1]]
    }
}

impl Csr<ControlEdge> {
    /// Count incoming edges one slot to the right of each row. Replace
    /// degrees by write cursors, then advance them to the final row ends.
    /// Only graphs with abrupt edges need a kind column in the transpose.
    pub(in crate::bytecode) fn backward(graph: &(impl Cfg + ?Sized), nodes: usize) -> Self {
        let mut starts = vec![0; nodes + 1];
        let mut handlers = false;
        for pc in 0..graph.count() {
            graph.successors(pc, &mut |target, kind| {
                if target < nodes {
                    starts[target + 1] += 1;
                    handlers |= kind == ControlEdge::Handler;
                }
            });
        }
        let mut size = 0;
        for cursor in &mut starts[1..] {
            size += std::mem::replace(cursor, size);
        }
        let mut targets = vec![0; size];
        let mut kinds = vec![ControlEdge::Normal; if handlers { size } else { 0 }];
        for pc in 0..graph.count() {
            graph.successors(pc, &mut |target, kind| {
                if target < nodes {
                    let cursor = &mut starts[target + 1];
                    targets[*cursor] = pc;
                    if handlers {
                        kinds[*cursor] = kind;
                    }
                    *cursor += 1;
                }
            });
        }
        Self {
            starts,
            targets,
            kinds,
        }
    }

    pub(in crate::bytecode) fn kind(&self, node: usize, index: usize) -> ControlEdge {
        self.kinds
            .get(self.starts[node] + index)
            .copied()
            .unwrap_or(ControlEdge::Normal)
    }
}
