//! The heap epoch as a type. A term runs from an epoch `Pre` to `Post`: a row that writes the heap, or runs guest code,
//! moves the epoch (`Post = Next<Pre>`), and a pure or read row keeps it. Ordering is then a type fact: a store is not a
//! `Term<_, S, S>`, so it cannot be swapped with a read (`reorder::swap`). Types only: every marker is zero-sized.

use core::marker::PhantomData;

mod sealed {
    pub trait Sealed {}
}

/// A heap epoch: the state a term runs in, as a type.
pub trait Epoch: sealed::Sealed {}

/// The first epoch of a program: nothing has moved the heap yet.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Start;

/// The epoch after `E`: one heap write or guest call later.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Next<E: Epoch>(PhantomData<E>);

impl sealed::Sealed for Start {}
impl Epoch for Start {}

impl<E: Epoch> sealed::Sealed for Next<E> {}
impl<E: Epoch> Epoch for Next<E> {}
