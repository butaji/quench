//! Term: the one homoiconic form of code, data and control.
//!
//! A term is an integer, a float, a symbol or a list of terms (the head is the first element,
//! as in Lisp). Terms are hash-consed in a `Store`: structurally equal terms are the same `T`,
//! so equality is O(1), sharing is free, and a term is directly usable as a memo key.

use std::hash::{Hash, Hasher};
use std::rc::Rc;

use rustc_hash::{FxHashMap, FxHasher};

mod gc;

/// A term: an index into its `Store`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct T(pub u32);

/// An interned symbol.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Sym(pub u32);

/// The shape of a term.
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

/// The index holds at most half its slots full: linear probing stays short.
const LOAD_NUM: usize = 1;
const LOAD_DEN: usize = 2;
const INDEX_MIN: usize = 1 << 10;
const GROWTH: usize = 2;

fn hash_node(node: &Node) -> u64 {
    let mut h = FxHasher::default();
    node.hash(&mut h);
    h.finish()
}

/// The hash-consing store for terms and symbols.
pub struct Store {
    nodes: Vec<Node>,
    /// Open-addressing index over `nodes`: each slot holds `T + 1` (0 is empty), so a node is
    /// stored once, in `nodes`, and the index costs four bytes a slot.
    index: Vec<u32>,
    /// Freed slots (`collect`), reused by `intern`; `freed[i]` marks them, so the index skips them.
    free: Vec<u32>,
    freed: Vec<bool>,
    /// The nodes in use: `nodes.len() - free.len()`, and the count the index holds.
    live: usize,
    /// The live count at which the next collection is due.
    gc_due_at: usize,
    names: Vec<Box<str>>,
    syms: FxHashMap<Box<str>, Sym>,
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
            nodes: Vec::new(),
            index: vec![0; INDEX_MIN],
            free: Vec::new(),
            freed: Vec::new(),
            live: 0,
            gc_due_at: 0,
            names: Vec::new(),
            syms: FxHashMap::default(),
            nil: T(0),
        };
        store.nil = store.intern(Node::List(Rc::from(Vec::new())));
        store
    }

    /// The term for `node`, shared with every structurally equal term.
    pub fn intern(&mut self, node: Node) -> T {
        let slot = match self.probe(&node) {
            Ok(t) => return t,
            Err(slot) => slot,
        };
        let t = match self.free.pop() {
            Some(i) => {
                self.nodes[i as usize] = node;
                self.freed[i as usize] = false;
                T(i)
            }
            None => {
                let t = T(u32::try_from(self.nodes.len()).expect("term store overflow"));
                self.nodes.push(node);
                self.freed.push(false);
                t
            }
        };
        self.index[slot] = t.0 + 1;
        self.live += 1;
        if self.live * LOAD_DEN > self.index.len() * LOAD_NUM {
            self.rebuild_index(self.index.len() * GROWTH);
        }
        t
    }

    /// The term holding `node` (`Ok`), or the empty index slot where it would go (`Err`).
    fn probe(&self, node: &Node) -> Result<T, usize> {
        let mask = self.index.len() - 1;
        let mut slot = hash_node(node) as usize & mask;
        loop {
            match self.index[slot] {
                0 => return Err(slot),
                s if self.nodes[(s - 1) as usize] == *node => return Ok(T(s - 1)),
                _ => slot = (slot + 1) & mask,
            }
        }
    }

    /// Rebuilds the index with `size` slots (a power of two, at least `INDEX_MIN`) over the live
    /// nodes.
    fn rebuild_index(&mut self, size: usize) {
        self.index = vec![0; size.max(INDEX_MIN)];
        for i in 0..self.nodes.len() {
            if self.freed[i] {
                continue;
            }
            let Err(slot) = self.probe(&self.nodes[i]) else { continue };
            self.index[slot] = u32::try_from(i + 1).expect("term store overflow");
        }
    }

    #[must_use]
    pub fn node(&self, t: T) -> &Node {
        &self.nodes[t.0 as usize]
    }

    pub fn sym(&mut self, name: &str) -> Sym {
        if let Some(&s) = self.syms.get(name) {
            return s;
        }
        let s = Sym(u32::try_from(self.names.len()).expect("symbol overflow"));
        self.names.push(name.into());
        self.syms.insert(name.into(), s);
        s
    }

    #[must_use]
    pub fn name(&self, s: Sym) -> &str {
        &self.names[s.0 as usize]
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
            Node::Bytes(b) => Some(&b[..]),
            _ => None,
        }
    }

    pub fn list(&mut self, items: &[T]) -> T {
        self.intern(Node::List(items.into()))
    }

    /// `(head items...)` with a symbol head.
    pub fn app(&mut self, head: &str, items: &[T]) -> T {
        let mut all = Vec::with_capacity(items.len() + 1);
        all.push(self.atom(head));
        all.extend_from_slice(items);
        self.list(&all)
    }

    #[must_use]
    pub fn as_int(&self, t: T) -> Option<i64> {
        match self.node(t) {
            Node::Int(i) => Some(*i),
            _ => None,
        }
    }

    #[must_use]
    pub fn as_f64(&self, t: T) -> Option<f64> {
        match self.node(t) {
            Node::F64(b) => Some(f64::from_bits(*b)),
            _ => None,
        }
    }

    #[must_use]
    pub fn as_sym(&self, t: T) -> Option<Sym> {
        match self.node(t) {
            Node::Sym(s) => Some(*s),
            _ => None,
        }
    }

    #[must_use]
    pub fn items(&self, t: T) -> Option<&[T]> {
        match self.node(t) {
            Node::List(items) => Some(&items[..]),
            _ => None,
        }
    }

    /// The items of a list term, shared with the store (no copy).
    #[must_use]
    pub fn items_rc(&self, t: T) -> Option<Rc<[T]>> {
        match self.node(t) {
            Node::List(items) => Some(Rc::clone(items)),
            _ => None,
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

    /// Nodes in use (allocated minus freed by `collect`).
    #[must_use]
    pub fn live(&self) -> usize {
        self.live
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }
}
