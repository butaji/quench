//! Building Blocks: atoms become `Ref`s, children wait on the build stack, and a node takes the
//! children pushed since its base.

use super::{Blocks, INLINE_MAX, INLINE_MIN, Kind, Mark, Ref};

impl Blocks {
    pub fn int(&mut self, i: i64) -> Ref {
        if (INLINE_MIN..=INLINE_MAX).contains(&i) {
            return Ref::of(Kind::Int, i as u32 & (u32::MAX >> super::KIND_BITS));
        }
        self.wide_ref(Kind::Wide, i as u64)
    }
    pub fn float(&mut self, f: f64) -> Ref {
        self.wide_ref(Kind::Float, f.to_bits())
    }
    fn wide_ref(&mut self, kind: Kind, bits: u64) -> Ref {
        self.wide.push(bits);
        Ref::of(kind, self.wide.len() as u32 - 1)
    }
    pub fn sym(&mut self, b: &[u8]) -> Ref {
        Ref::of(Kind::Sym, self.syms.intern(b))
    }
    pub fn str(&mut self, b: &[u8]) -> Ref {
        Ref::of(Kind::Str, self.syms.intern(b))
    }

    /// Pushes a child of the node being built.
    #[inline]
    pub fn push(&mut self, r: Ref) {
        self.stack.push(r);
    }
    /// Where the children of a node started now begin.
    #[inline]
    pub fn base(&self) -> usize {
        self.stack.len()
    }
    /// The node `head` over the children pushed since `base`.
    pub fn node(&mut self, head: Ref, base: usize) -> Ref {
        self.kids.extend_from_slice(&self.stack[base..]);
        self.stack.truncate(base);
        self.finish(head)
    }
    /// The node `head` over `kids`.
    pub fn node_of(&mut self, head: Ref, kids: &[Ref]) -> Ref {
        self.kids.extend_from_slice(kids);
        self.finish(head)
    }
    /// The list of the items pushed since `base`: the first is its head.
    pub fn list(&mut self, base: usize) -> Ref {
        match self.stack.get(base) {
            Some(&head) => self.node(head, base + 1),
            None => self.finish(Ref::NONE),
        }
    }
    fn finish(&mut self, head: Ref) -> Ref {
        self.heads.push(head);
        self.spans.push(self.kids.len() as u32);
        Ref::of(Kind::Node, self.heads.len() as u32 - 1)
    }

    pub fn mark(&self) -> Mark {
        Mark { nodes: self.heads.len(), kids: self.kids.len(), wide: self.wide.len(), stack: self.stack.len() }
    }
    /// Drops every node, wide atom and pending child made after `m`; symbols stay interned.
    pub fn truncate(&mut self, m: Mark) {
        self.heads.truncate(m.nodes);
        self.spans.truncate(m.nodes + 1);
        self.kids.truncate(m.kids);
        self.wide.truncate(m.wide);
        self.stack.truncate(m.stack);
    }
}
