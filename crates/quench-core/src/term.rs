//! Term: the one homoiconic form of code, data and control.
//!
//! A term is an integer, a float, a symbol or a list of terms (the head is the first element,
//! as in Lisp). Terms are hash-consed in a `Store`: structurally equal terms are the same `T`,
//! so equality is O(1), sharing is free, and a term is directly usable as a memo key.
//!
//! A store has two parts. The mapped base holds the terms of a booted image (`image`), read in
//! place from a read-only mapping; terms `0..base.len()` live there. The overlay holds every term
//! interned since, in `nodes`: term `base.len() + i` is `nodes[i]`. The base is closed (its lists
//! hold base terms only) and never changes, so collection frees overlay nodes alone.

use std::cell::OnceCell;
use std::hash::Hasher;
use std::rc::Rc;

use rustc_hash::FxHasher;

mod base;
mod gc;
pub use gc::CellLiveness;
mod names;

pub use base::{Base, Layout, Map, NAME_BYTES, RECORD_WORDS, TAG_BYTES, TAG_COUNT, TAG_F64, TAG_INT, TAG_LIST, TAG_SYM, WORD, index_for};

/// A term: an index into its `Store`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[repr(transparent)]
pub struct T(pub u32);

/// An interned symbol.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Sym(pub u32);

/// The shape of a term, as it is built.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Node {
    Int(i64),
    /// Bits of an `f64`, so nodes hash and compare structurally.
    F64(u64),
    Sym(Sym),
    /// A byte string: source text, Lua strings, JS string storage before a layout fact.
    Bytes(Rc<[u8]>),
    /// Shared, so the index and the node list hold one copy and a list's items can be read
    /// without copying them out of the store.
    List(Rc<[T]>),
}

/// The shape of a term as it is read: a view, whether the term is in the overlay or in the
/// mapped base.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NodeRef<'a> {
    Int(i64),
    F64(u64),
    Sym(Sym),
    Bytes(&'a [u8]),
    List(&'a [T]),
}

impl Node {
    /// The view of this node.
    #[must_use]
    pub fn view(&self) -> NodeRef<'_> {
        match self {
            Self::Int(i) => NodeRef::Int(*i),
            Self::F64(b) => NodeRef::F64(*b),
            Self::Sym(s) => NodeRef::Sym(*s),
            Self::Bytes(b) => NodeRef::Bytes(&b[..]),
            Self::List(items) => NodeRef::List(&items[..]),
        }
    }
}

/// The hash of a node's view. It is the same in every run: the index of a mapped base was built
/// with it.
#[must_use]
pub fn hash_view(node: NodeRef) -> u64 {
    let mut h = FxHasher::default();
    match node {
        NodeRef::Int(i) => {
            h.write_u32(TAG_INT);
            h.write_u64(i as u64);
        }
        NodeRef::F64(b) => {
            h.write_u32(TAG_F64);
            h.write_u64(b);
        }
        NodeRef::Sym(s) => {
            h.write_u32(TAG_SYM);
            h.write_u32(s.0);
        }
        NodeRef::Bytes(b) => {
            h.write_u32(TAG_BYTES);
            h.write(b);
        }
        NodeRef::List(items) => {
            h.write_u32(TAG_LIST);
            h.write_usize(items.len());
            for t in items {
                h.write_u32(t.0);
            }
        }
    }
    h.finish()
}

/// The index holds at most half its slots full: linear probing stays short.
pub(super) const LOAD_NUM: usize = 1;
pub(super) const LOAD_DEN: usize = 2;
const INDEX_MIN: usize = 1 << 10;
const GROWTH: usize = 2;

/// The first empty slot of `index` on `view`'s probe sequence (the index is never full).
#[must_use]
pub fn empty_slot(index: &[u32], view: NodeRef) -> usize {
    let mask = index.len() - 1;
    let mut slot = hash_view(view) as usize & mask;
    while index[slot] != 0 {
        slot = (slot + 1) & mask;
    }
    slot
}

/// The hash-consing store for terms and symbols.
pub struct Store {
    /// The mapped base of a booted image, if the store was restored from one.
    base: Option<Base>,
    /// The overlay: term `base_len() + i` is `nodes[i]`. Freed slots hold `Int(0)`.
    nodes: Vec<Node>,
    /// Open-addressing index over the overlay: each slot holds `T + 1` (0 is empty), so a node is
    /// stored once, in `nodes`, and the index costs four bytes a slot.
    index: Vec<u32>,
    /// Freed overlay positions (`collect`), reused by `intern`; `freed[i]` marks them, so the index
    /// skips them.
    free: Vec<u32>,
    freed: Vec<bool>,
    /// The overlay nodes in use: `nodes.len() - free.len()`, and the count the index holds.
    live: usize,
    /// The nodes and run-time cell slots in use, counted as they are allocated and reset by a
    /// collection, and the count at which the next one is due (both kept by `term::gc`).
    in_use: usize,
    gc_at: usize,
    /// The names interned after the base's, in symbol order after them.
    owned: Vec<Box<str>>,
    /// The name index, built on the first lookup by name over every name then present.
    syms: OnceCell<names::NameIndex>,
    /// The empty list, interned at construction.
    pub nil: T,
}

impl Default for Store {
    fn default() -> Self {
        Self::new()
    }
}

impl Store {
    #[must_use]
    pub fn new() -> Self {
        let mut store = Self {
            base: None,
            nodes: Vec::new(),
            index: vec![0; INDEX_MIN],
            free: Vec::new(),
            freed: Vec::new(),
            live: 0,
            in_use: 0,
            gc_at: gc::GC_MIN_LIVE,
            owned: Vec::new(),
            syms: OnceCell::new(),
            nil: T(0),
        };
        store.nil = store.intern(Node::List(Rc::from(Vec::new())));
        store
    }

    /// A store whose terms are `base`'s, named by `names` (the symbols of the image, in order).
    #[must_use]
    pub fn from_base(base: Base, name_slots: Vec<u32>) -> Self {
        let nil = base.nil();
        let used = base.names();
        Self {
            base: Some(base),
            nodes: Vec::new(),
            index: vec![0; INDEX_MIN],
            free: Vec::new(),
            freed: Vec::new(),
            live: 0,
            in_use: 0,
            gc_at: gc::GC_MIN_LIVE,
            owned: Vec::new(),
            syms: OnceCell::from(names::NameIndex::from_slots(name_slots, used)),
            nil,
        }
    }

    /// The bytes of the mapped image this store was restored from (none for a store built fresh).
    #[must_use]
    pub fn image_bytes(&self) -> &[u8] {
        self.base.as_ref().map_or(&[], Base::bytes)
    }

    /// The number of terms in the mapped base (0 for a store built from source).
    #[must_use]
    pub fn base_len(&self) -> usize {
        self.base.as_ref().map_or(0, Base::terms)
    }

    /// The term for `node`, shared with every structurally equal term.
    pub fn intern(&mut self, node: Node) -> T {
        let slot = match self.probe(node.view()) {
            Ok(t) => return t,
            Err(slot) => slot,
        };
        let i = match self.free.pop() {
            Some(i) => {
                self.nodes[i as usize] = node;
                self.freed[i as usize] = false;
                i as usize
            }
            None => {
                self.nodes.push(node);
                self.freed.push(false);
                self.nodes.len() - 1
            }
        };
        let t = T(u32::try_from(self.base_len() + i).expect("term store overflow"));
        self.index[slot] = t.0 + 1;
        self.live += 1;
        self.in_use += 1;
        if self.live * LOAD_DEN > self.index.len() * LOAD_NUM {
            self.rebuild_index(self.index.len() * GROWTH);
        }
        t
    }

    /// The term holding `view` (`Ok`), or the empty overlay slot where it would go (`Err`).
    fn probe(&self, view: NodeRef) -> Result<T, usize> {
        if let Some(t) = self.base.as_ref().and_then(|b| b.find(view)) {
            return Ok(t);
        }
        let mask = self.index.len() - 1;
        let mut slot = hash_view(view) as usize & mask;
        loop {
            match self.index[slot] {
                0 => return Err(slot),
                s if self.node(T(s - 1)) == view => return Ok(T(s - 1)),
                _ => slot = (slot + 1) & mask,
            }
        }
    }

    /// Rebuilds the overlay index with `size` slots (a power of two, at least `INDEX_MIN`) over
    /// the live overlay nodes.
    fn rebuild_index(&mut self, size: usize) {
        let base = self.base_len();
        self.index = vec![0; size.max(INDEX_MIN)];
        for i in 0..self.nodes.len() {
            if self.freed[i] {
                continue;
            }
            let slot = empty_slot(&self.index, self.nodes[i].view());
            self.index[slot] = u32::try_from(base + i + 1).expect("term store overflow");
        }
    }

    /// The shape of term `t`.
    #[must_use]
    pub fn node(&self, t: T) -> NodeRef<'_> {
        let base = self.base_len();
        let i = t.0 as usize;
        match &self.base {
            Some(b) if i < base => b.node(i),
            _ => self.nodes[i - base].view(),
        }
    }

    pub fn sym(&mut self, name: &str) -> Sym {
        if let Some(s) = self.index().get(self.names_view(), name) {
            return s;
        }
        let s = Sym(u32::try_from(self.name_count()).expect("symbol overflow"));
        let Self { base, owned, syms, .. } = self;
        owned.push(name.into());
        let names = names::Names { base: base.as_ref(), owned };
        if let Some(index) = syms.get_mut() {
            index.insert(names, s);
        }
        s
    }

    /// The names of the store: the base's, then those interned since.
    fn names_view(&self) -> names::Names<'_> {
        names::Names { base: self.base.as_ref(), owned: &self.owned }
    }

    /// The name index, built over the names present on its first use.
    fn index(&self) -> &names::NameIndex {
        self.syms.get_or_init(|| names::NameIndex::of(self.names_view()))
    }

    /// The symbol index's slots, as the image holds them.
    #[must_use]
    pub fn name_slots(&self) -> &[u32] {
        self.index().slots()
    }

    /// The number of symbols.
    #[must_use]
    pub fn name_count(&self) -> usize {
        self.names_view().len()
    }

    #[must_use]
    pub fn name(&self, s: Sym) -> &str {
        self.names_view().get(s.0 as usize)
    }

    /// Every symbol's name, in symbol order.
    pub fn names(&self) -> impl Iterator<Item = &str> + '_ {
        (0..self.name_count()).map(move |i| self.name(Sym(u32::try_from(i).expect("symbol overflow"))))
    }

    pub fn int(&mut self, i: i64) -> T {
        self.intern(Node::Int(i))
    }

    pub fn f64(&mut self, f: f64) -> T {
        self.intern(Node::F64(f.to_bits()))
    }

    pub fn atom(&mut self, name: &str) -> T {
        let s = self.sym(name);
        self.intern(Node::Sym(s))
    }

    pub fn sym_term(&mut self, s: Sym) -> T {
        self.intern(Node::Sym(s))
    }

    pub fn bytes(&mut self, b: &[u8]) -> T {
        self.intern(Node::Bytes(b.into()))
    }

    #[must_use]
    pub fn as_bytes(&self, t: T) -> Option<&[u8]> {
        match self.node(t) {
            NodeRef::Bytes(b) => Some(b),
            _ => None,
        }
    }

    pub fn list(&mut self, items: &[T]) -> T {
        self.intern(Node::List(items.into()))
    }

    /// `(head items...)` with a symbol head.
    pub fn app(&mut self, head: &str, items: &[T]) -> T {
        let head = self.sym(head);
        self.app_sym(head, items)
    }

    /// `(head items...)` with its head symbol already interned.
    pub fn app_sym(&mut self, head: Sym, items: &[T]) -> T {
        let mut all = Vec::with_capacity(items.len() + 1);
        all.push(self.sym_term(head));
        all.extend_from_slice(items);
        self.list(&all)
    }

    #[must_use]
    pub fn as_int(&self, t: T) -> Option<i64> {
        match self.node(t) {
            NodeRef::Int(i) => Some(i),
            _ => None,
        }
    }

    #[must_use]
    pub fn as_f64(&self, t: T) -> Option<f64> {
        match self.node(t) {
            NodeRef::F64(b) => Some(f64::from_bits(b)),
            _ => None,
        }
    }

    #[must_use]
    pub fn as_sym(&self, t: T) -> Option<Sym> {
        match self.node(t) {
            NodeRef::Sym(s) => Some(s),
            _ => None,
        }
    }

    #[must_use]
    pub fn items(&self, t: T) -> Option<&[T]> {
        match self.node(t) {
            NodeRef::List(items) => Some(items),
            _ => None,
        }
    }

    /// The items of a list term, shared with the store (no copy for an overlay list; a copy for
    /// a list of the mapped base).
    #[must_use]
    pub fn items_rc(&self, t: T) -> Option<Rc<[T]>> {
        let i = (t.0 as usize).checked_sub(self.base_len());
        match i.map(|i| &self.nodes[i]) {
            Some(Node::List(items)) => Some(Rc::clone(items)),
            _ => self.items(t).map(Rc::from),
        }
    }

    /// The head symbol of a list term.
    #[must_use]
    pub fn head(&self, t: T) -> Option<Sym> {
        self.items(t).and_then(|items| items.first()).and_then(|&h| self.as_sym(h))
    }

    /// Whether `t` is the symbol `name` (no interning: a name never seen is never equal).
    #[must_use]
    pub fn is(&self, t: T, name: &str) -> bool {
        self.as_sym(t).is_some_and(|s| self.name(s) == name)
    }

    /// Nodes in use: the base and the overlay nodes not freed by `collect`.
    #[must_use]
    /// The terms in use, with their ids: every term but the freed overlay nodes.
    pub fn live_views(&self) -> impl Iterator<Item = (usize, NodeRef<'_>)> + '_ {
        let base = self.base_len();
        (0..self.len())
            .filter(move |&t| t < base || !self.freed[t - base])
            .map(move |t| (t, self.node(T(u32::try_from(t).expect("term store overflow")))))
    }

    pub fn live(&self) -> usize {
        self.base_len() + self.live
    }

    /// Every term slot, in use or freed.
    #[must_use]
    pub fn len(&self) -> usize {
        self.base_len() + self.nodes.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}
