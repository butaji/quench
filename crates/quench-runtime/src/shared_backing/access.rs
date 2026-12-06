//! The errors and results of a shared data block's accesses, and its read-modify-write operations.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccessError {
    Bounds,
    Alignment,
    Width,
    Maximum,
    Poisoned,
    Waiters,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WaitResult {
    NotEqual,
    Ok,
    TimedOut,
    Cancelled,
}
#[derive(Debug, Clone, Copy)]
pub enum Rmw {
    Add,
    Sub,
    And,
    Or,
    Xor,
    Exchange,
    CompareExchange(u64),
}
