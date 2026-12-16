//! The cross-run memo: `run(p) = memo[spec(⟦L⟧, p, facts)]`, kept across runs.
//!
//! A memoized block is the same block, not a second path: `Memo<B>` is a `Block` whose
//! materialization is `B`'s, with a store in front. A hit decodes exactly the value `B` would have
//! built (law: `decode(encode(x)) == x`); a miss builds it and records it. Nothing downstream can
//! tell a hit from a miss except by time.
//!
//! - Key (SSOT): what the block was specialized from, and nothing else: the program's source, the
//!   block's own source span, the facts it assumed, and the engine that built it
//!   ([`key::MemoKey`]). A different fact set is a different key, so a stale entry is never hit.
//! - Reactive: an entry lists the observed assumptions it relied on ([`assume::Assumption`]).
//!   A mutation that refutes one retires the entry ([`deps::DepIndex`]) and the store keeps a
//!   tombstone, so the next run neither hits it nor re-checks it. No entry is validated on use.
//! - Edge: a store is opened once per program; the engine and program digests are checked there,
//!   once ([`store::Store::open`]). Past that edge every lookup is trusted.
//! - Recursive and lazy: a composed block's entry names its children by key, and a decoded parent
//!   holds its children as cold `Lazy<Memo<C>>` cells, so a run loads only the blocks it demands.
//!   Shared children are stored once (the store is content-addressed).
//! - Prefetch: the store keeps the order in which the last run first demanded its entries
//!   ([`order::FirstUse`]); opening advises the head of that order, and each demand advises the
//!   entry ranked next, one step ahead of its use.
//! - Zero compositional cost: `Memo<B>` is generic over `B` (no `dyn`), and a ready cell is read
//!   through `Lazy::peek`, so after the first demand the memo costs nothing.

pub mod assume;
pub mod deps;
pub mod digest;
pub mod key;
pub mod memo;
pub mod order;
pub mod persist;
pub mod store;

pub use assume::{Assumption, DepId};
pub use digest::Digest;
pub use key::{EngineId, MemoKey};
pub use memo::{Memo, Memoized};
pub use persist::{Corrupt, Decoder, Encoder, Kind, Persist};
pub use store::{EntryId, Store};
