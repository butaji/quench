//! Row-lookup facts: an engine table answered for a key. The rows stay in the engine; this crate mints the proof that
//! the table answered. Each table is one `Tag`, so each lookup is one fact and never a fact shared by two tables.

use core::marker::PhantomData;

use crate::proof::{Fact, Proven, check_with, proven, sealed::Sealed};

/// A table an engine lookup reads. Sealed here: a table exists as a fact only where this crate names it.
pub trait Tag: Sealed + 'static {}

/// The table `T` answered for the key: the subject is the `u32` key the lookup was made with.
pub struct Found<T: Tag>(PhantomData<T>);

impl<T: Tag> Clone for Found<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T: Tag> Copy for Found<T> {}

impl<T: Tag> Sealed for Found<T> {}

impl<T: Tag> Fact for Found<T> {
    type Subject = u32;
}

/// The engine's answer for `key` is a row (or a value): `found` is what the table returned, and `None` refuses.
/// The proof exists only where the table answered, so the caller never holds a row it did not look up.
#[inline(always)]
pub fn prove_found<T: Tag, R>(key: u32, found: Option<R>) -> Option<(R, Proven<Found<T>>)> {
    let proof = check_with(Found::<T>(PhantomData), key, found.is_some())?;
    found.map(|row| (row, proof))
}

/// The row a table always answers with (no refusal exists): the proof that it answered, without an `Option`.
#[inline(always)]
pub fn prove_found_present<T: Tag, R>(key: u32, row: R) -> (R, Proven<Found<T>>) {
    (row, proven(Found::<T>(PhantomData), key))
}

macro_rules! tables {
    ($($(#[$meta:meta])* $name:ident),* $(,)?) => {
        $(
            $(#[$meta])*
            #[derive(Clone, Copy, Debug, PartialEq, Eq)]
            pub struct $name;
            impl Sealed for $name {}
            impl Tag for $name {}
        )*
    };
}

tables! {
    /// The unary row of a plain record's operator.
    FixedUnaryTable,
    /// The equality row of an equality operator.
    EqualityTable,
    /// The projected operator row of an operand form.
    OperatorTable,
    /// The proven operand form of a record.
    ProvenFormTable,
    /// The guarded row of a register pair.
    GuardedTable,
    /// The fused int32 comparison jump.
    Int32CompareTable,
    /// The entry form of a linked callee.
    EntryFormTable,
    /// The plain call a forwarding call simplifies to.
    ForwardedTable,
    /// The nullish comparison jump.
    NullishTable,
    /// The boolean comparison jump.
    BooleanTable,
    /// The comparison jump of an operator and its operand kinds.
    CompareTable,
    /// The frame call row of a record.
    FrameCallTable,
    /// The local field row of a local slot's read.
    LocalFieldTable,
    /// The plain own `length` read's row.
    PlainOwnLengthTable,
    /// The row a field miss moves to.
    FieldMissTable,
    /// The by-name load's table row.
    NameTable,
    /// The window scope of a running function.
    WindowScopeTable,
    /// The binding index of a declared name.
    DeclaredBindingTable,
    /// The capture load that settles on a root binding.
    CaptureRootTable,
    /// The store form a site's hint fixes.
    StoreFormTable,
    /// The first-run kind of a returning field read.
    ReturningKindTable,
    /// The returning field row a miss moves to.
    ReturningRowTable,
    /// The own constant a probe found.
    OwnConstantTable,
    /// The native typed row of an element kind.
    NativeTypedTable,
    /// The formed row of a nested read's second hop.
    NestedTable,
    /// The frame-local row of a local record.
    FrameLocalTable,
    /// The two-argument field row of a Math call.
    TwoArgumentTable,
    /// The row a store's observed site moves to.
    ObservedStoreTable,
}
