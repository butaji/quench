//! A small set of layout ids: the layouts a slot's direct objects may have (`Referent::Layouts`), or the layouts a
//! register may hold (`Proved::layouts`). A single layout is a set of one.

/// Up to `LayoutSet::CAPACITY` distinct layout ids, sorted ascending, the unused ids zero, so equal sets are equal words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LayoutSet {
    ids: [u32; LayoutSet::CAPACITY],
    len: u8,
}

impl LayoutSet {
    /// The most layouts a set holds; a join past it keeps the shape alone (`Referent::join`).
    pub const CAPACITY: usize = 4;

    /// The set of no layout.
    pub const EMPTY: Self = Self {
        ids: [0; LayoutSet::CAPACITY],
        len: 0,
    };

    /// Whether the set holds no layout.
    pub fn is_empty(self) -> bool {
        self.len == 0
    }

    /// The set of the one layout `layout`.
    pub fn one(layout: u32) -> Self {
        Self {
            ids: [layout, 0, 0, 0],
            len: 1,
        }
    }

    /// The layout of a set of one, else `None`.
    pub fn single(self) -> Option<u32> {
        (self.len == 1).then_some(self.ids[0])
    }

    /// The layouts of `self` and `other` together, or `None` where they hold more than `CAPACITY`.
    pub fn union(self, other: Self) -> Option<Self> {
        other.iter().try_fold(self, |set, layout| set.with(layout))
    }

    /// The layouts both sets hold, ascending: empty where they share none (`Referent::meet`).
    pub fn intersection(self, other: Self) -> Self {
        self.iter()
            .filter(|&layout| other.contains(layout))
            .fold(Self::EMPTY, |set, layout| set.with(layout).unwrap_or(set))
    }

    /// Every layout of the set, ascending.
    pub fn iter(self) -> impl Iterator<Item = u32> {
        self.ids.into_iter().take(usize::from(self.len))
    }

    fn contains(self, layout: u32) -> bool {
        self.iter().any(|held| held == layout)
    }

    /// The set with `layout` added, in its sorted place; `None` where the set is full.
    fn with(self, layout: u32) -> Option<Self> {
        if self.contains(layout) {
            return Some(self);
        }
        let len = usize::from(self.len);
        if len == Self::CAPACITY {
            return None;
        }
        let at = self.iter().take_while(|&held| held < layout).count();
        let mut ids = self.ids;
        ids.copy_within(at..len, at + 1);
        ids[at] = layout;
        Some(Self {
            ids,
            len: self.len + 1,
        })
    }
}
