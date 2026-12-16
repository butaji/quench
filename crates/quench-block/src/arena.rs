//! Blocks live in one arena of flat arrays, named by index.

use std::collections::HashMap;

use quench_lattice::reactive::{Dependent, Graph};
use quench_lattice::{DepId, Exact, Facts};
use quench_machine::{Signature, Slot};
use quench_stack::lazy::Phase;

use crate::Language;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct BlockId(pub u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RowId(pub u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct LazyId(pub u32);

/// A run of `Arena::children`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    pub start: u32,
    pub len: u32,
}

/// One block. Every variant is a composition of blocks by index, so a node is one small word
/// pair and a tree is a walk over flat arrays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Node {
    Row(RowId),
    Seq(Span),
    Par(Span),
    /// Takes a `Bit` and the arm's inputs; both arms have one signature.
    Choose {
        then: BlockId,
        otherwise: BlockId,
    },
    /// The body maps the state to a `Bit` (go round again) and the next state.
    Loop(BlockId),
    Call(BlockId),
    Lazy(LazyId),
}

/// What a lazy block is computed from.
#[derive(Clone, Debug)]
pub enum Source<S> {
    Load(S),
    Specialize { block: BlockId, facts: Box<[Facts]> },
}

/// All blocks of a program: nodes and signatures by `BlockId`, rows by `RowId`, lazy blocks by
/// `LazyId`, and the dependency graph that retires residuals.
pub struct Arena<L: Language> {
    nodes: Vec<Node>,
    signatures: Vec<Signature>,
    children: Vec<BlockId>,
    rows: Vec<L::Row>,
    pub(crate) sources: Vec<Source<L::Source>>,
    pub(crate) phases: Vec<Phase>,
    pub(crate) resolved: Vec<Option<BlockId>>,
    pub(crate) graph: Graph,
    memo: HashMap<(BlockId, Box<[Facts]>), BlockId>,
}

impl<L: Language> Default for Arena<L> {
    fn default() -> Self {
        Self {
            nodes: Vec::new(),
            signatures: Vec::new(),
            children: Vec::new(),
            rows: Vec::new(),
            sources: Vec::new(),
            phases: Vec::new(),
            resolved: Vec::new(),
            graph: Graph::default(),
            memo: HashMap::new(),
        }
    }
}

impl<L: Language> Arena<L> {
    fn push(&mut self, node: Node, signature: Signature) -> BlockId {
        self.nodes.push(node);
        self.signatures.push(signature);
        BlockId(self.nodes.len() as u32 - 1)
    }

    fn span(&mut self, blocks: &[BlockId]) -> Span {
        let start = self.children.len() as u32;
        self.children.extend_from_slice(blocks);
        Span {
            start,
            len: blocks.len() as u32,
        }
    }

    pub fn row(&mut self, row: L::Row, signature: Signature) -> BlockId {
        self.rows.push(row);
        self.push(Node::Row(RowId(self.rows.len() as u32 - 1)), signature)
    }

    /// `blocks[0]` then `blocks[1]` ...: each one's results are the next one's inputs.
    pub fn seq(&mut self, blocks: &[BlockId]) -> BlockId {
        let (first, last) = (blocks[0], blocks[blocks.len() - 1]);
        let signature = Signature {
            params: self.signature(first).params.clone(),
            results: self.signature(last).results.clone(),
        };
        let span = self.span(blocks);
        self.push(Node::Seq(span), signature)
    }

    /// The blocks side by side: inputs and results are the concatenation of theirs.
    pub fn par(&mut self, blocks: &[BlockId]) -> BlockId {
        let mut signature = Signature::default();
        for block in blocks {
            signature.params.extend(&self.signature(*block).params);
            signature.results.extend(&self.signature(*block).results);
        }
        let span = self.span(blocks);
        self.push(Node::Par(span), signature)
    }

    pub fn choose(&mut self, then: BlockId, otherwise: BlockId) -> BlockId {
        assert_eq!(
            self.signature(then),
            self.signature(otherwise),
            "the arms of a choice differ"
        );
        let arm = self.signature(then);
        let signature = Signature {
            params: [Slot::Bit]
                .into_iter()
                .chain(arm.params.iter().copied())
                .collect(),
            results: arm.results.clone(),
        };
        self.push(Node::Choose { then, otherwise }, signature)
    }

    pub fn repeat(&mut self, body: BlockId) -> BlockId {
        let state = self.signature(body).params.clone();
        let signature = Signature {
            params: state.clone(),
            results: state,
        };
        self.push(Node::Loop(body), signature)
    }

    pub fn call(&mut self, callee: BlockId) -> BlockId {
        let signature = self.signature(callee).clone();
        self.push(Node::Call(callee), signature)
    }

    /// A block whose code loads on first demand.
    pub fn deferred(&mut self, source: L::Source, signature: Signature) -> BlockId {
        self.lazy(Source::Load(source), signature)
    }

    /// `block` specialized to `facts` (one per parameter), built on first demand and shared by
    /// every use with the same facts. Parameters take the slots their facts chose.
    pub fn specialize(&mut self, block: BlockId, facts: &[Facts]) -> BlockId {
        let key = (block, Box::<[Facts]>::from(facts));
        if let Some(known) = self.memo.get(&key) {
            return *known;
        }
        let params = facts.iter().map(|fact| exact_slot(fact.repr)).collect();
        let signature = Signature {
            params,
            results: self.signature(block).results.clone(),
        };
        let lazy = self.lazy(
            Source::Specialize {
                block,
                facts: key.1.clone(),
            },
            signature,
        );
        self.memo.insert(key, lazy);
        lazy
    }

    fn lazy(&mut self, source: Source<L::Source>, signature: Signature) -> BlockId {
        self.sources.push(source);
        self.phases.push(Phase::Cold);
        self.resolved.push(None);
        self.push(Node::Lazy(LazyId(self.sources.len() as u32 - 1)), signature)
    }

    /// `dep` changed: every residual built on it goes cold and is rebuilt on its next demand.
    pub fn retire(&mut self, dep: DepId) {
        for Dependent(lazy) in self.graph.change(dep) {
            self.phases[lazy as usize] = Phase::Cold;
            self.resolved[lazy as usize] = None;
        }
    }

    pub fn node(&self, block: BlockId) -> Node {
        self.nodes[block.0 as usize]
    }

    pub fn signature(&self, block: BlockId) -> &Signature {
        &self.signatures[block.0 as usize]
    }

    pub fn children(&self, span: Span) -> &[BlockId] {
        &self.children[span.start as usize..(span.start + span.len) as usize]
    }

    pub fn row_of(&self, row: RowId) -> &L::Row {
        &self.rows[row.0 as usize]
    }

    /// The block a lazy block resolved to, once demanded.
    pub fn resolved(&self, lazy: LazyId) -> Option<BlockId> {
        self.resolved[lazy.0 as usize]
    }
}

fn exact_slot(repr: Exact<Slot>) -> Slot {
    match repr {
        Exact::Is(slot) => slot,
        Exact::None | Exact::Any => Slot::Tagged,
    }
}
