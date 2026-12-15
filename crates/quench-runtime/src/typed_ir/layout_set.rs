//! A small set of layout ids: the layouts a slot's direct objects may have (`Referent::Layouts`), or the layouts a
//! register may hold (`Proved::layouts`). A single layout is a set of one. Past `LayoutSet::CAPACITY` a set is `Many`,
//! the top of the lattice: the layout is unknown and only the shape is kept.

use crate::typed_ir::Lattice;
use quench_edge::LayoutId;

/// The filler of an unused slot in a set's ids: the zero layout, which no set names.
const UNUSED: LayoutId = LayoutId::from_raw(0);

/// Up to `LayoutSet::CAPACITY` distinct layout ids, sorted ascending, the unused ids zero, so equal sets are equal words.
/// `Many` names no layout the set can prove: it is the top, unknown beyond the shape.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayoutSet {
    Set { ids: [LayoutId; LayoutSet::CAPACITY], len: u8 },
    Many,
}

impl LayoutSet {
    /// The most layouts a set holds; a join past it is `Many`.
    pub const CAPACITY: usize = 4;

    /// The set of no layout.
    pub const EMPTY: Self = Self::Set {
        ids: [UNUSED; LayoutSet::CAPACITY],
        len: 0,
    };

    /// Whether the set holds no layout.
    pub fn is_empty(self) -> bool {
        matches!(self, Self::Set { len: 0, .. })
    }

    /// The set of the one layout `layout`.
    pub fn one(layout: LayoutId) -> Self {
        Self::Set {
            ids: [layout, UNUSED, UNUSED, UNUSED],
            len: 1,
        }
    }

    /// The layout of a set of one, else `None`.
    pub fn single(self) -> Option<LayoutId> {
        match self {
            Self::Set { ids, len: 1 } => Some(ids[0]),
            Self::Set { .. } | Self::Many => None,
        }
    }

    /// Every layout of the set, ascending. `Many` names none.
    pub fn iter(self) -> impl Iterator<Item = LayoutId> {
        let (ids, len) = match self {
            Self::Set { ids, len } => (ids, usize::from(len)),
            Self::Many => ([UNUSED; LayoutSet::CAPACITY], 0),
        };
        ids.into_iter().take(len)
    }

    fn contains(self, layout: LayoutId) -> bool {
        self.iter().any(|held| held == layout)
    }

    /// The set with `layout` added, in its sorted place; `Many` where the set is full.
    fn with(self, layout: LayoutId) -> Self {
        match self {
            Self::Many => Self::Many,
            Self::Set { .. } if self.contains(layout) => self,
            Self::Set { len, .. } if usize::from(len) == Self::CAPACITY => Self::Many,
            Self::Set { mut ids, len } => {
                let len = usize::from(len);
                let at = self.iter().take_while(|&held| held < layout).count();
                ids.copy_within(at..len, at + 1);
                ids[at] = layout;
                Self::Set {
                    ids,
                    len: len as u8 + 1,
                }
            }
        }
    }
}

/// The layouts of a set form a lattice: `join` is the union, `Many` past `CAPACITY`; `meet` is the intersection, with
/// `Many` the unit (an unknown layout narrows to the other set).
impl Lattice for LayoutSet {
    const TOP: Self = Self::Many;
    const BOTTOM: Self = Self::EMPTY;

    fn join(self, other: Self) -> Self {
        match (self, other) {
            (Self::Many, _) | (_, Self::Many) => Self::Many,
            _ => other.iter().fold(self, Self::with),
        }
    }

    fn meet(self, other: Self) -> Self {
        match (self, other) {
            (Self::Many, set) | (set, Self::Many) => set,
            _ => self
                .iter()
                .filter(|&layout| other.contains(layout))
                .fold(Self::EMPTY, Self::with),
        }
    }
}
