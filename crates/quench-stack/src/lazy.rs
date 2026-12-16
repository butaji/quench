//! One lazy block. Every on-demand value in Quench (a parsed body, a decoded residual, a lowered
//! Wasm function, a compiled matcher, a stencil, a builtin module, a process-wide table) is a
//! `Lazy<B>`: it starts as `B::Source`, becomes `B::Ready` the first time something demands it,
//! and can be prefetched before that when the next use is known. Laziness is a property of the
//! block's type: `B: Block` says how its source materializes, and `demand` and `prefetch` are the
//! only ways to reach the ready value, so no caller re-implements the cold/ready ladder.
//!
//! `Lazy` is the single-thread cell (state per VM, program or function); `SharedLazy` is the
//! process-wide one (`static`s), which runs `materialize` once and keeps its result, error included.
//! A block the guest can observe keeps its state where its context does (`Holds`, a heap slot
//! the collector traces) and is demanded through `demand_held`.

use std::cell::UnsafeCell;
use std::convert::Infallible;
use std::sync::OnceLock;

mod source;
pub use source::{Owned, Snapshot};

/// A block kind: what its source is, what it materializes into, and how.
pub trait Block {
    /// The recipe kept until the first demand: bytes, a span, a key, or `()` when the context
    /// alone builds the block.
    type Source;
    /// The materialized block.
    type Ready;
    /// The ambient state materializing needs (`()`, `&mut Vm`, a program).
    type Ctx<'c>
    where
        Self: 'c;
    /// Why materializing can fail (`Infallible` when it cannot).
    type Error;

    fn materialize(source: &Self::Source, ctx: Self::Ctx<'_>) -> Result<Self::Ready, Self::Error>;
}

/// A block's phase, for blocks whose state lives outside a `Lazy` (a heap-resident group whose
/// state a collector or a snapshot reads): the same three steps every lazy block goes through.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Phase {
    Cold,
    Materializing,
    Ready,
}

/// Two states, so a `Ready` value whose type has a niche (a non-null pointer) carries the
/// state with no tag word: `Lazy<Fresh<Box<T>>>` is one word.
enum State<B: Block> {
    Cold(B::Source),
    Ready(B::Ready),
}

/// A block materialized on first demand, owned by one thread.
pub struct Lazy<B: Block> {
    state: UnsafeCell<State<B>>,
}

impl<B: Block> Lazy<B>
where
    B::Source: Snapshot,
{
    /// A block that materializes from `source` on its first demand.
    pub const fn new(source: B::Source) -> Self {
        Self {
            state: UnsafeCell::new(State::Cold(source)),
        }
    }

    /// A block that is ready from the start (built eagerly, or restored).
    pub const fn ready(ready: B::Ready) -> Self {
        Self {
            state: UnsafeCell::new(State::Ready(ready)),
        }
    }

    /// The ready block, materializing it on first use. A failure leaves the source in place, so a
    /// later demand retries. Demanding a block from inside its own `materialize` is a bug and panics.
    #[inline]
    pub fn demand(&self, ctx: B::Ctx<'_>) -> Result<&B::Ready, B::Error> {
        match self.peek() {
            Some(ready) => Ok(ready),
            None => self.materialize(ctx),
        }
    }

    /// Materializes the block ahead of its first demand, where the next use is known and
    /// materializing now is cheaper than on the demand path.
    pub fn prefetch(&self, ctx: B::Ctx<'_>) -> Result<(), B::Error> {
        self.demand(ctx).map(drop)
    }

    /// The ready block, without materializing it.
    #[inline]
    pub fn peek(&self) -> Option<&B::Ready> {
        // SAFETY: a `Ready` state is never replaced through `&self`, so the borrow outlives no write.
        match unsafe { &*self.state.get() } {
            State::Ready(ready) => Some(ready),
            State::Cold(_) => None,
        }
    }

    /// The ready block for mutation, without materializing it.
    pub fn peek_mut(&mut self) -> Option<&mut B::Ready> {
        match self.state.get_mut() {
            State::Ready(ready) => Some(ready),
            State::Cold(_) => None,
        }
    }

    /// Releases a ready block back to `source` through a shared borrow, dropping it.
    ///
    /// # Safety
    /// No reference from `peek`, `demand` or `demand_mut` into the block is live.
    pub unsafe fn release_shared(&self, source: B::Source) {
        // SAFETY: per the contract; the write drops the block the state held.
        drop(unsafe { self.state.get().replace(State::Cold(source)) });
    }

    /// The ready block for mutation, materializing it on first use.
    pub fn demand_mut(&mut self, ctx: B::Ctx<'_>) -> Result<&mut B::Ready, B::Error> {
        self.demand(ctx)?;
        Ok(self.peek_mut().expect("a demanded block is ready"))
    }

    /// Releases a ready block back to `source`, returning what it held.
    pub fn release(&mut self, source: B::Source) -> Option<B::Ready> {
        match std::mem::replace(self.state.get_mut(), State::Cold(source)) {
            State::Ready(ready) => Some(ready),
            State::Cold(_) => None,
        }
    }

    #[cold]
    #[inline(never)]
    fn materialize(&self, ctx: B::Ctx<'_>) -> Result<&B::Ready, B::Error> {
        let state = self.state.get();
        // SAFETY: snapshot cannot call user code. End the borrow before handing
        // control to the block. No reference into the cell escapes to user code.
        let State::Cold(source) = (unsafe { &*state }) else {
            unreachable!("demand materializes only a cold block")
        };
        let mark = Materializing::enter(state.cast());
        let source = source.snapshot();
        let built = B::materialize(&source, ctx);
        drop(mark);
        let built = built?;
        // SAFETY: no outstanding source reference. Publish before dropping
        // the old recipe, so a destructor also sees the ready value.
        drop(unsafe { state.replace(State::Ready(built)) });
        let State::Ready(ready) = (unsafe { &*state }) else {
            unreachable!("just made ready")
        };
        Ok(ready)
    }
}

/// The blocks this thread is materializing. A demand of one of them from inside its own
/// `materialize` creates a dependency cycle, so reject it before building again.
/// Two block states keep `Lazy` one word for niche-carrying blocks, so the mark lives here.
struct Materializing(*const ());

thread_local! {
    static MATERIALIZING: std::cell::RefCell<Vec<*const ()>> = const { std::cell::RefCell::new(Vec::new()) };
}

impl Materializing {
    fn enter(block: *const ()) -> Self {
        MATERIALIZING.with_borrow_mut(|blocks| {
            assert!(
                !blocks.contains(&block),
                "a lazy block was demanded while it materialized"
            );
            blocks.push(block);
        });
        Self(block)
    }
}

impl Drop for Materializing {
    fn drop(&mut self) {
        MATERIALIZING.with_borrow_mut(|blocks| blocks.retain(|block| *block != self.0));
    }
}

impl<B: Block<Error = Infallible>> Lazy<B>
where
    B::Source: Snapshot,
{
    /// The ready block of an infallible block, materialized on first use.
    #[inline]
    pub fn get(&self, ctx: B::Ctx<'_>) -> &B::Ready {
        let Ok(ready) = self.demand(ctx);
        ready
    }
}

impl<B: Block> Default for Lazy<B>
where
    B::Source: Default + Snapshot,
{
    fn default() -> Self {
        Self::new(B::Source::default())
    }
}

impl<B: Block> Clone for Lazy<B>
where
    B::Source: Snapshot,
    B::Ready: Clone,
{
    fn clone(&self) -> Self {
        // SAFETY: snapshot cannot reenter and a published ready value is stable.
        let state = match unsafe { &*self.state.get() } {
            State::Cold(source) => State::Cold(source.snapshot()),
            State::Ready(ready) => State::Ready(ready.clone()),
        };
        Self {
            state: UnsafeCell::new(state),
        }
    }
}

impl<B: Block> std::fmt::Debug for Lazy<B>
where
    B::Source: Snapshot,
    B::Ready: std::fmt::Debug,
{
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.peek().fmt(f)
    }
}

/// The block a `Default` value materializes into: tables and side records allocated on first use.
pub struct Fresh<T>(std::marker::PhantomData<T>);

impl<T: Default> Block for Fresh<T> {
    type Source = ();
    type Ready = T;
    type Ctx<'c>
        = ()
    where
        Self: 'c;
    type Error = Infallible;

    fn materialize((): &(), (): ()) -> Result<T, Self::Error> {
        Ok(T::default())
    }
}

/// The block its source function builds: `static X: SharedLazy<Compute<T>> = SharedLazy::computed(build)`.
pub struct Compute<T>(std::marker::PhantomData<T>);

impl<T> Block for Compute<T> {
    type Source = fn() -> T;
    type Ready = T;
    type Ctx<'c>
        = ()
    where
        Self: 'c;
    type Error = Infallible;

    fn materialize(build: &fn() -> T, (): ()) -> Result<T, Infallible> {
        Ok(build())
    }
}

/// The block its source function derives from a borrowed context, such as the function or
/// program that owns the cell: `Lazy::derived(Function::plan)`.
pub struct Derive<C: ?Sized, T>(std::marker::PhantomData<(fn(&C), T)>);

impl<C: ?Sized + 'static, T> Block for Derive<C, T> {
    type Source = fn(&C) -> T;
    type Ready = T;
    type Ctx<'c>
        = &'c C
    where
        Self: 'c;
    type Error = Infallible;

    fn materialize(derive: &fn(&C) -> T, context: &C) -> Result<T, Infallible> {
        Ok(derive(context))
    }
}

impl<T> Lazy<Compute<T>> {
    pub const fn computed(build: fn() -> T) -> Self {
        Self::new(build)
    }
}

impl<C: ?Sized + 'static, T> Lazy<Derive<C, T>> {
    pub const fn derived(derive: fn(&C) -> T) -> Self {
        Self::new(derive)
    }
}

impl<T> SharedLazy<Compute<T>> {
    pub const fn computed(build: fn() -> T) -> Self {
        Self::new(build)
    }
}

impl<C: ?Sized + 'static, T> SharedLazy<Derive<C, T>> {
    pub const fn derived(derive: fn(&C) -> T) -> Self {
        Self::new(derive)
    }
}

/// The store of a block whose state its context keeps rather than a `Lazy` cell: a guest-visible
/// block (a realm builtin family, a host module's members) lives in the guest heap, which the
/// collector traces and a snapshot saves, so its stage is a heap slot. The block kind, its
/// source and `materialize` are the same `Block` as every other lazy block; only the cell differs.
pub trait Holds<B: Block> {
    fn phase(&self, source: &B::Source) -> Phase;
    fn set_phase(&mut self, source: &B::Source, phase: Phase);
    /// The context `materialize` runs in, borrowed from the store.
    fn ctx(&mut self) -> B::Ctx<'_>;
}

/// `Lazy::demand` for a held block: a cold block builds once, and finishes `Ready` whether or not
/// building succeeded (a guest initializer that failed half way is not run again, as
/// `SharedLazy` keeps its error). A demand while it is `Materializing` (its own initializer
/// reading a member) leaves it as it is: the guest observes the member still pending.
pub fn demand_held<B: Block, H: Holds<B>>(store: &mut H, source: &B::Source) -> Result<(), B::Error> {
    if store.phase(source) != Phase::Cold {
        return Ok(());
    }
    store.set_phase(source, Phase::Materializing);
    let built = B::materialize(source, store.ctx());
    store.set_phase(source, Phase::Ready);
    built.map(drop)
}

/// A process-wide block, materialized once by its first demand from any thread. Its result,
/// failure included, stays for the life of the process.
pub struct SharedLazy<B: Block> {
    source: B::Source,
    cell: OnceLock<Result<B::Ready, B::Error>>,
}

impl<B: Block> SharedLazy<B> {
    pub const fn new(source: B::Source) -> Self {
        Self {
            source,
            cell: OnceLock::new(),
        }
    }

    /// The ready block, materializing it on first use; every later demand sees the same result.
    #[inline]
    pub fn demand(&self, ctx: B::Ctx<'_>) -> Result<&B::Ready, &B::Error> {
        self.cell
            .get_or_init(|| B::materialize(&self.source, ctx))
            .as_ref()
    }

    /// Materializes the block ahead of its first demand.
    pub fn prefetch(&self, ctx: B::Ctx<'_>) {
        let _ = self.demand(ctx);
    }

    /// The ready block, without materializing it.
    pub fn peek(&self) -> Option<&B::Ready> {
        self.cell.get().and_then(|built| built.as_ref().ok())
    }
}

impl<B: Block<Error = Infallible>> SharedLazy<B> {
    /// The ready block of an infallible block, materialized on first use.
    #[inline]
    pub fn get(&self, ctx: B::Ctx<'_>) -> &B::Ready {
        match self.demand(ctx) {
            Ok(ready) => ready,
            Err(never) => match *never {},
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Block, Lazy, SharedLazy};
    use std::cell::Cell;
    use std::convert::Infallible;

    struct Square;
    impl Block for Square {
        type Source = u32;
        type Ready = u32;
        type Ctx<'c> = &'c Cell<u32>;
        type Error = Infallible;
        fn materialize(source: &u32, calls: &Cell<u32>) -> Result<u32, Infallible> {
            calls.set(calls.get() + 1);
            Ok(source * source)
        }
    }

    struct Parse;
    impl Block for Parse {
        type Source = &'static str;
        type Ready = u32;
        type Ctx<'c> = ();
        type Error = std::num::ParseIntError;
        fn materialize(source: &&'static str, (): ()) -> Result<u32, Self::Error> {
            source.parse()
        }
    }

    #[test]
    fn demand_materializes_once_and_prefetch_is_a_demand() {
        let calls = Cell::new(0);
        let block = Lazy::<Square>::new(7);
        assert_eq!(block.peek(), None);
        block.prefetch(&calls).unwrap();
        let Ok(ready) = block.demand(&calls);
        assert_eq!((*ready, calls.get()), (49, 1));
    }

    #[test]
    fn a_failed_demand_keeps_the_source_and_release_returns_the_block() {
        let mut block = Lazy::<Parse>::new("x");
        assert!(block.demand(()).is_err());
        assert!(block.demand(()).is_err());
        assert_eq!(block.release("12"), None);
        assert_eq!(block.demand(()), Ok(&12));
        assert_eq!(block.release("1"), Some(12));
        let mut table = Lazy::<super::Fresh<Vec<u8>>>::default();
        let Ok(rows) = table.demand_mut(());
        rows.push(1);
        assert_eq!(table.peek(), Some(&vec![1]));
        static SHARED: SharedLazy<Parse> = SharedLazy::new("5");
        static BUILT: SharedLazy<super::Compute<u32>> = SharedLazy::computed(|| 3);
        assert_eq!(*BUILT.get(()), 3);
        let derived = Lazy::<super::Derive<str, usize>>::derived(str::len);
        assert_eq!(*derived.get("four"), 4);
        assert_eq!(SHARED.demand(()), Ok(&5));
    }

    struct Recur;
    impl Block for Recur {
        type Source = ();
        type Ready = u8;
        type Ctx<'c>
            = &'c Lazy<Recur>
        where
            Self: 'c;
        type Error = Infallible;
        fn materialize((): &(), cell: &Lazy<Recur>) -> Result<u8, Infallible> {
            Ok(*cell.get(cell))
        }
    }

    #[test]
    #[should_panic(expected = "demanded while it materialized")]
    fn a_reentrant_demand_panics() {
        let cell = Lazy::<Recur>::new(());
        cell.get(&cell);
    }
}
