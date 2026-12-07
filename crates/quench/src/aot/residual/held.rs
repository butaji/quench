//! The shared contents an analysis value holds (`kinds::Val`: a text, the pieces of a concatenation, a set of arrays,
//! classes or closures), each kept once in its thread's arena and named by its index there. A value is then a few
//! words with no owner, so a state of values copies as memory and drops as nothing; the solve copies, joins and
//! compares whole states per instruction. The arena keeps each distinct contents once and lives as long as its thread,
//! which is the one compile that made the values (`kinds::lowered`).

use super::kinds::Piece;
use std::rc::Rc;

/// A handle on contents of type `T` in its thread's arena (`Arena`).
pub(super) struct Held<T: ?Sized + Arena>(u32, std::marker::PhantomData<*const T>);

/// A content type with an arena of its own per thread.
pub(super) trait Arena {
    /// The index of `contents` in this thread's arena, which keeps it there.
    fn keep(contents: Rc<Self>) -> u32;
    /// The contents at `index` in this thread's arena.
    fn get(index: u32) -> Rc<Self>;
}

/// The arena of an interned content type: each contents, and its index by contents.
type Interned<T> = std::cell::RefCell<(Vec<Rc<T>>, rustc_hash::FxHashMap<Rc<T>, u32>)>;

/// Arenas that keep each distinct contents once (`keep` finds an equal one first): the solve joins the same few class
/// sets, texts and array sets at thousands of pcs, and a copy per join made them crypto's largest compile fact. Its compile peak: 36 MB to 18 MB.
macro_rules! interned_arenas {
    ($($content:ty),* $(,)?) => {$(
        const _: () = {
            std::thread_local!(static INTERNED: Interned<$content> = Default::default());

            impl Arena for $content {
                fn keep(contents: Rc<Self>) -> u32 {
                    INTERNED.with_borrow_mut(|(held, index)| {
                        *index.entry(Rc::clone(&contents)).or_insert_with(|| {
                            held.push(contents);
                            (held.len() - 1) as u32
                        })
                    })
                }

                fn get(index: u32) -> Rc<Self> {
                    INTERNED.with_borrow(|(held, _)| Rc::clone(&held[index as usize]))
                }
            }
        };
    )*};
}
interned_arenas!(str, [(u32, u32)], [u32]);

/// The pieces of a concatenation hold kinds, which have no hash: each is kept as made.
impl Arena for [Piece] {
    fn keep(contents: Rc<Self>) -> u32 {
        PIECES.with_borrow_mut(|held| {
            held.push(contents);
            (held.len() - 1) as u32
        })
    }

    fn get(index: u32) -> Rc<Self> {
        PIECES.with_borrow(|held| Rc::clone(&held[index as usize]))
    }
}

std::thread_local!(static PIECES: std::cell::RefCell<Vec<Rc<[Piece]>>> = const {
    std::cell::RefCell::new(Vec::new())
});

macro_rules! from {
    ($($content:ty: $($source:ty),*;)*) => {$($(
        impl From<$source> for Held<$content> {
            fn from(source: $source) -> Self {
                Self::new(source)
            }
        }
    )*)*};
}
from! {
    str: &str, String, Rc<str>;
    [Piece]: Vec<Piece>, Rc<[Piece]>;
    [(u32, u32)]: Vec<(u32, u32)>, Rc<[(u32, u32)]>;
    [u32]: Vec<u32>, Rc<[u32]>;
}

impl<T: ?Sized + Arena> Held<T> {
    /// Keeps `contents` in the arena.
    pub(super) fn new(contents: impl Into<Rc<T>>) -> Self {
        Self(T::keep(contents.into()), std::marker::PhantomData)
    }

    /// The contents this handle names.
    pub(super) fn get(self) -> Rc<T> {
        T::get(self.0)
    }
}

impl<T: ?Sized + Arena> Clone for Held<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T: ?Sized + Arena> Copy for Held<T> {}

/// Two handles are equal when their contents are: an interned arena's equal contents share an index, the pieces' do not.
impl<T: ?Sized + Arena + PartialEq> PartialEq for Held<T> {
    fn eq(&self, other: &Self) -> bool {
        self.0 == other.0 || self.get() == other.get()
    }
}

impl<T: ?Sized + Arena + std::fmt::Debug> std::fmt::Debug for Held<T> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.get().fmt(formatter)
    }
}

impl std::fmt::Display for Held<str> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.get())
    }
}

/// Ids a value names, as a slice: none, one held inline, or a held set's (`Val::objects`, `Val::closures`).
pub(super) enum Ids {
    Empty,
    One([u32; 1]),
    Held(Rc<[u32]>),
}

impl std::ops::Deref for Ids {
    type Target = [u32];

    fn deref(&self) -> &[u32] {
        match self {
            Self::Empty => &[],
            Self::One(id) => id,
            Self::Held(ids) => ids,
        }
    }
}
