//! The shared contents an analysis value holds (`kinds::Val`: a text, the pieces of a concatenation, a set of arrays,
//! classes or closures), each kept once in its thread's arena and named by its index there. A value is then a few
//! words with no owner, so a state of values copies as memory and drops as nothing; the solve copies, joins and
//! compares whole states per instruction. The arena is append-only and lives as long as its thread, which is the one
//! compile that made the values (`kinds::lowered`).

use super::kinds::Piece;
use std::rc::Rc;

/// A handle on contents of type `T` in its thread's arena (`Arena`).
pub(super) struct Held<T: ?Sized + Arena>(u32, std::marker::PhantomData<*const T>);

/// A content type with an arena of its own per thread.
pub(super) trait Arena {
    /// Runs `with` over this thread's arena of `Self`.
    fn arena<R>(with: impl FnOnce(&mut Vec<Rc<Self>>) -> R) -> R;
}

macro_rules! arenas {
    ($($content:ty),* $(,)?) => {$(
        impl Arena for $content {
            fn arena<R>(with: impl FnOnce(&mut Vec<Rc<Self>>) -> R) -> R {
                std::thread_local!(static ARENA: std::cell::RefCell<Vec<Rc<$content>>> = const {
                    std::cell::RefCell::new(Vec::new())
                });
                ARENA.with(|arena| with(&mut arena.borrow_mut()))
            }
        }
    )*};
}
arenas!(str, [Piece], [(u32, u32)], [u32]);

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
        let contents = contents.into();
        T::arena(|arena| {
            arena.push(contents);
            Self((arena.len() - 1) as u32, std::marker::PhantomData)
        })
    }

    /// The contents this handle names.
    pub(super) fn get(self) -> Rc<T> {
        T::arena(|arena| Rc::clone(&arena[self.0 as usize]))
    }
}

impl<T: ?Sized + Arena> Clone for Held<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T: ?Sized + Arena> Copy for Held<T> {}

/// Two handles are equal when their contents are: the arena keeps each value made, not one per distinct contents.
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
