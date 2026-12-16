//! One homoiconic term (spec decision 15): a head, an atom, children and a fact signature,
//! hash-consed in flat arrays, so equal terms are one `TermId` and a term is its own key.

use std::collections::HashMap;

use crate::{SigId, Signature};

/// What a term is. Heads are data: interned names, the core ones first, a language extension's
/// after. A head means nothing by itself; the rules over it give it meaning.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Head(pub u32);

macro_rules! core_heads {
    ($($name:ident = $text:literal,)*) => {
        const CORE: &[&str] = &[$($text),*];
        core_heads!(@ids 0, $($name,)*);
    };
    (@ids $n:expr, $name:ident, $($rest:ident,)*) => {
        impl Head { pub const $name: Self = Self($n); }
        core_heads!(@ids $n + 1, $($rest,)*);
    };
    (@ids $n:expr,) => {};
}

core_heads! {
    // A pattern variable: atom = its index, signature = its guard.
    HOLE = "hole",
    // A literal word: atom = its bits.
    LIT = "lit",
    // A parameter of the enclosing block: atom = its index.
    VAR = "var",
    // A block (abstraction): its body.
    BLOCK = "block",
    SEQ = "seq",
    BRANCH = "branch",
    LOOP = "loop",
    CALL = "call",
    // Vertical composition: a term one stage later, and a hole in it filled now.
    QUOTE = "quote",
    SPLICE = "splice",
    // Delimited continuations: the delimiter, and the capture of the rest up to it.
    RESET = "reset",
    SHIFT = "shift",
    // A rule: pattern, replacement.
    RULE = "rule",
    // A site the engine rewrites lazily and retires: atom = its cell.
    LINK = "link",
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TermId(pub u32);

#[derive(Clone, PartialEq, Eq, Hash)]
struct Key {
    head: Head,
    atom: u64,
    sig: SigId,
    children: Box<[TermId]>,
}

/// Every term of a program, with its heads and signatures.
pub struct Terms {
    heads: Vec<Head>,
    atoms: Vec<u64>,
    sigs: Vec<SigId>,
    spans: Vec<(u32, u32)>,
    children: Vec<TermId>,
    interned: HashMap<Key, TermId>,
    names: Vec<&'static str>,
    named: HashMap<&'static str, Head>,
    signatures: Vec<Signature>,
    signed: HashMap<Signature, SigId>,
}

impl Default for Terms {
    fn default() -> Self {
        let mut terms = Self {
            heads: Vec::new(),
            atoms: Vec::new(),
            sigs: Vec::new(),
            spans: Vec::new(),
            children: Vec::new(),
            interned: HashMap::new(),
            names: Vec::new(),
            named: HashMap::new(),
            signatures: Vec::new(),
            signed: HashMap::new(),
        };
        for name in CORE {
            terms.head(name);
        }
        terms.sign(Signature::any());
        terms
    }
}

impl Terms {
    /// The head named `name`, interned on first use (a language extension's heads).
    pub fn head(&mut self, name: &'static str) -> Head {
        if let Some(head) = self.named.get(name) {
            return *head;
        }
        let head = Head(self.names.len() as u32);
        self.names.push(name);
        self.named.insert(name, head);
        head
    }

    pub fn name(&self, head: Head) -> &'static str {
        self.names[head.0 as usize]
    }

    pub fn sign(&mut self, signature: Signature) -> SigId {
        if let Some(id) = self.signed.get(&signature) {
            return *id;
        }
        let id = SigId(self.signatures.len() as u32);
        self.signatures.push(signature.clone());
        self.signed.insert(signature, id);
        id
    }

    /// The term `(head atom children...)` with `sig`, shared with any equal term.
    pub fn make(&mut self, head: Head, atom: u64, sig: SigId, children: &[TermId]) -> TermId {
        let key = Key {
            head,
            atom,
            sig,
            children: children.into(),
        };
        if let Some(term) = self.interned.get(&key) {
            return *term;
        }
        let term = TermId(self.heads.len() as u32);
        let start = self.children.len() as u32;
        self.children.extend_from_slice(children);
        self.heads.push(head);
        self.atoms.push(atom);
        self.sigs.push(sig);
        self.spans.push((start, children.len() as u32));
        self.interned.insert(key, term);
        term
    }

    /// A term that knows nothing yet: its facts rise as rules learn them.
    pub fn node(&mut self, head: Head, atom: u64, children: &[TermId]) -> TermId {
        self.make(head, atom, SigId::ANY, children)
    }

    /// Pattern variable `index`, matching any term whose output entails `guard`.
    pub fn hole(&mut self, index: u32, guard: crate::Facts) -> TermId {
        let sig = self.sign(Signature::value(guard));
        self.make(Head::HOLE, u64::from(index), sig, &[])
    }

    pub fn head_of(&self, term: TermId) -> Head {
        self.heads[term.0 as usize]
    }

    pub fn atom(&self, term: TermId) -> u64 {
        self.atoms[term.0 as usize]
    }

    pub fn sig_of(&self, term: TermId) -> SigId {
        self.sigs[term.0 as usize]
    }

    pub fn signature(&self, term: TermId) -> &Signature {
        &self.signatures[self.sig_of(term).0 as usize]
    }

    pub fn children(&self, term: TermId) -> &[TermId] {
        let (start, len) = self.spans[term.0 as usize];
        &self.children[start as usize..(start + len) as usize]
    }

    /// The same term with other children (and its own head, atom and signature).
    pub fn with_children(&mut self, term: TermId, children: &[TermId]) -> TermId {
        let (head, atom, sig) = (self.head_of(term), self.atom(term), self.sig_of(term));
        self.make(head, atom, sig, children)
    }

    /// A digest of `term` that is the same in every run: heads by name, signatures by value,
    /// so the cross-run memo can key residuals by it.
    pub fn digest(&self, term: TermId) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::hash::DefaultHasher::new();
        self.name(self.head_of(term)).hash(&mut hasher);
        self.atom(term).hash(&mut hasher);
        self.signature(term).hash(&mut hasher);
        for child in self.children(term) {
            self.digest(*child).hash(&mut hasher);
        }
        hasher.finish()
    }

    /// Size in terms, counting shared subterms each time they occur.
    pub fn size(&self, term: TermId) -> u32 {
        1 + self
            .children(term)
            .iter()
            .map(|child| self.size(*child))
            .sum::<u32>()
    }
}
