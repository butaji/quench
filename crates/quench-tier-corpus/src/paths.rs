//! Repository paths (from the root) of the corpus's ratchet and debt lists, read by the gate and the census.

/// The programs' reached-fallback offender list, one `kind operation (reason)` per line.
pub const FALLBACKS: &str = "crates/quench-tier-corpus/fallbacks.txt";
/// The whole-program tier-order violations, one `program higher>lower` per line.
pub const TIER_ORDER: &str = "crates/quench-tier-corpus/tier_order.txt";
/// The ops b-jit runs in more than the interpreter, shrink-only.
pub const TIER_INVERSIONS: &str = "crates/quench-tier-corpus/tier_inversions.txt";
/// The ops the default mode runs in more than b-jit, shrink-only.
pub const DEFAULT_INVERSIONS: &str = "crates/quench-tier-corpus/tier_inversions_default.txt";
