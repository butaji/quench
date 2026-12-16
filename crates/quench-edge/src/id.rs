//! Typed identifiers: one `Id<F>` per family of dense numbers the runtime names. An id of one family does not convert
//! to another, so passing a layout's id where a shape's goes fails to compile. Families are sealed: the markers below
//! are the only ones, and only this crate names them.

use core::fmt;
use core::marker::PhantomData;

mod sealed {
    pub trait Sealed {}
}

/// A family of dense identifiers. Sealed: implemented only by the markers of this module.
pub trait IdFamily: sealed::Sealed + Copy + Eq + 'static {
    /// The family's name, for `Debug`.
    const NAME: &'static str;
}

macro_rules! families {
    ($($(#[$doc:meta])* $name:ident),* $(,)?) => {
        $(
            $(#[$doc])*
            #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
            pub enum $name {}

            impl sealed::Sealed for $name {}

            impl IdFamily for $name {
                const NAME: &'static str = stringify!($name);
            }
        )*
    };
}

families! {
    /// An interned property or binding name.
    Atom,
    /// An environment record's run in the environment arena: its first word's index.
    EnvironmentRun,
    /// An array backing's run in the element arena: its header's first word's index.
    ElementRun,
    /// A shape: an object's field offsets, forms and departures.
    Shape,
    /// A layout: a shape with its prototype link, flags and storage form.
    Layout,
    /// A layout in the JSON parser's key transition table.
    JsonPath,
    /// An edge leaving a JSON key path.
    JsonEdge,
    /// A file in the initialization order of an AOT image.
    ImageFile,
    /// A function: its index in a program's regions.
    Function,
    /// A site: a pc, or an operand feedback site, of a function.
    Site,
    /// A region: a graph of blocks.
    Region,
    /// A registry frame: one live entry's frame.
    Frame,
    /// An owner space: one kind of dependency, whose owners are dense within it.
    Space,
    /// A slot: a value cell of the heap.
    Slot,
    /// Alternative allocation sites of an abstract value.
    SiteSet,
    /// Fields written on every incoming path of an abstract reference.
    FieldSet,
    /// Alternative texts of an abstract string.
    TextSet,
    /// A string's id in a program set's text table.
    Text,
    /// A constant's id in a program set's constant table.
    Constant,
    /// A block of a region: its index in the region's blocks.
    Block,
    /// A program-wide fact.
    Global,
}

/// A dense identifier of family `F`: the raw number of one entity of that family, and no other family's.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Id<F: IdFamily>(u32, PhantomData<F>);

impl<F: IdFamily> Id<F> {
    /// Mints the id `raw` of this family. Crate-private: the edge is the only minter.
    pub(crate) const fn new(raw: u32) -> Self {
        Self(raw, PhantomData)
    }

    /// Decodes an id from the raw number an edge reads: a packed dependency word, an AOT image, or a fixed table.
    /// Core code takes its ids from those edges, never from arithmetic on another family's id.
    pub const fn from_raw(raw: u32) -> Self {
        Self::new(raw)
    }

    /// The dense number: the index of the entity in its family's table, as the edge encodes it.
    pub const fn raw(self) -> u32 {
        self.0
    }

    /// The index of the entity in its family's table.
    pub const fn index(self) -> usize {
        self.0 as usize
    }
}

/// An id as the operand word a compiled tier embeds (its raw number, zero-extended).
impl<F: IdFamily> From<Id<F>> for u64 {
    fn from(id: Id<F>) -> Self {
        u64::from(id.0)
    }
}

/// A dense integer-backed identifier that indexes flat arrays and bitsets directly,
/// preventing unrelated key families from being mixed.
pub trait DenseKey: Copy + Eq {
    /// Zero-based dense table index.
    fn index(self) -> usize;

    /// Reconstructs the key from its zero-based dense table index.
    fn from_index(index: usize) -> Self;
}

/// Implements [`DenseKey`] for each newtype `Name(repr)` over an unsigned integer: its index is the integer
/// widened, and its key is rebuilt by narrowing the index back to the integer.
#[macro_export]
macro_rules! dense_key {
    ($($name:ident($repr:ty)),* $(,)?) => {
        $(
            impl $crate::DenseKey for $name {
                #[inline]
                fn index(self) -> usize {
                    self.0 as usize
                }

                #[inline]
                fn from_index(index: usize) -> Self {
                    Self(index as $repr)
                }
            }
        )*
    };
}

impl DenseKey for u32 {
    #[inline]
    fn index(self) -> usize {
        self as usize
    }

    #[inline]
    fn from_index(index: usize) -> Self {
        index as Self
    }
}

impl DenseKey for u16 {
    #[inline]
    fn index(self) -> usize {
        usize::from(self)
    }

    #[inline]
    fn from_index(index: usize) -> Self {
        index as Self
    }
}

impl DenseKey for usize {
    #[inline]
    fn index(self) -> usize {
        self
    }

    #[inline]
    fn from_index(index: usize) -> Self {
        index
    }
}

impl<F: IdFamily> DenseKey for Id<F> {
    #[inline]
    fn index(self) -> usize {
        Self::index(self)
    }

    #[inline]
    fn from_index(index: usize) -> Self {
        Self::from_raw(index as u32)
    }
}

/// The mint of one family's ids: dense numbers from zero, one per entity the runtime creates, in creation order.
pub struct IdMint<F: IdFamily> {
    next: u32,
    family: PhantomData<F>,
}

impl<F: IdFamily> IdMint<F> {
    /// A mint whose first id is zero.
    pub const fn new() -> Self {
        Self { next: 0, family: PhantomData }
    }

    /// A mint whose next id is `next`: the ids below it are taken, as a table of that many entries holds them.
    pub const fn resumed(next: u32) -> Self {
        Self { next, family: PhantomData }
    }

    /// Mints the next dense id of the family.
    pub fn mint(&mut self) -> Id<F> {
        let id = Id::new(self.next);
        self.next += 1;
        id
    }
}

impl<F: IdFamily> Default for Id<F> {
    /// The id zero, which names no entity of a family whose ids start at zero.
    fn default() -> Self {
        Self::new(0)
    }
}

impl<F: IdFamily> Default for IdMint<F> {
    fn default() -> Self {
        Self::new()
    }
}

impl<F: IdFamily> fmt::Debug for Id<F> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}({})", F::NAME, self.0)
    }
}

/// The id of a shape.
pub type ShapeId = Id<Shape>;
/// The id of a layout.
pub type LayoutId = Id<Layout>;
/// The id of a function (a code body's index).
pub type FunctionId = Id<Function>;
/// The id of a site (a pc or feedback site).
pub type SiteId = Id<Site>;
/// The id of a registry frame.
pub type FrameId = Id<Frame>;
/// The mint of registry frame ids.
pub type FrameMint = IdMint<Frame>;
/// The mint of shape ids: the shape table's index of each shape, minted in creation order.
pub type ShapeMint = IdMint<Shape>;
/// The id of a dependency's owner space.
pub type SpaceId = Id<Space>;
