//! Building Blocks: atoms become `Ref`s, items wait on the build stack, and a node takes the
//! items pushed since its base.

use super::{Blocks, INLINE_MAX, INLINE_MIN, KIND_BITS, Kind, Mark, Ref};

impl Blocks {
    pub fn int(&mut self, i: i64) -> Ref {
        if (INLINE_MIN..=INLINE_MAX).contains(&i) {
            return Ref::of(Kind::Int, i as u32 & (u32::MAX >> KIND_BITS));
        }
        self.wide_ref(Kind::Wide, i as u64)
    }
    pub fn float(&mut self, f: f64) -> Ref {
        self.wide_ref(Kind::Float, f.to_bits())
    }
    pub(super) fn wide_ref(&mut self, kind: Kind, bits: u64) -> Ref {
        self.wide.push(bits);
        Ref::of(kind, self.wide.len() as u32 - 1)
    }
    pub fn symbol(&mut self, b: &[u8]) -> Ref {
        Ref::of(Kind::Sym, self.syms.intern(b))
    }
    pub fn string(&mut self, b: &[u8]) -> Ref {
        Ref::of(Kind::Str, self.syms.intern(b))
    }

    /// Pushes an item of the node being built.
    #[inline]
    pub fn push(&mut self, r: Ref) {
        self.stack.push(r);
    }
    /// Where the items of a node started now begin.
    #[inline]
    pub fn base(&self) -> usize {
        self.stack.len()
    }
    /// The node of the items pushed since `base`.
    pub fn close(&mut self, base: usize) -> Ref {
        let start = self.items.len();
        self.items.extend_from_slice(&self.stack[base..]);
        self.stack.truncate(base);
        self.finish(start)
    }
    /// The node `head` over the children pushed since `base`.
    #[inline]
    pub fn node(&mut self, head: Ref, base: usize) -> Ref {
        let start = self.items.len();
        self.items.push(head);
        self.items.extend_from_slice(&self.stack[base..]);
        self.stack.truncate(base);
        self.finish(start)
    }
    /// The node of `items`.
    pub fn node_of(&mut self, items: &[Ref]) -> Ref {
        let start = self.items.len();
        self.items.extend_from_slice(items);
        self.finish(start)
    }
    /// Appends `r` to node `n`'s items. A node that is not last in `items` is moved to the end
    /// first (its old span is garbage until `truncate`).
    pub fn grow(&mut self, n: u32, r: Ref) {
        let (s, e) = self.ranges[n as usize];
        let s = if e as usize == self.items.len() {
            s
        } else {
            let at = self.items.len();
            self.items.extend_from_within(s as usize..e as usize);
            at as u32
        };
        self.items.push(r);
        self.ranges[n as usize] = (s, self.items.len() as u32);
    }
    fn finish(&mut self, start: usize) -> Ref {
        self.ranges.push((start as u32, self.items.len() as u32));
        Ref::node(self.ranges.len() as u32 - 1)
    }

    /// The number of nodes in the store.
    pub fn nodes(&self) -> u32 {
        self.ranges.len() as u32
    }

    pub fn mark(&self) -> Mark {
        Mark { nodes: self.ranges.len(), items: self.items.len(), wide: self.wide.len(), stack: self.stack.len(), syms: self.syms.len() }
    }
    /// Drops every node, wide atom and pending item made after `m`; symbols stay interned.
    pub fn truncate(&mut self, m: Mark) {
        self.ranges.truncate(m.nodes);
        self.items.truncate(m.items);
        self.wide.truncate(m.wide);
        self.stack.truncate(m.stack);
    }
    /// Drops the nodes and the symbols made after `m`; the VM must also release its
    /// symbol-to-string cache and clear cached symbol ids on strings.
    pub fn truncate_symbols(&mut self, m: Mark) -> usize {
        self.truncate(m);
        self.syms.truncate(m.syms);
        self.syms.len()
    }
}
