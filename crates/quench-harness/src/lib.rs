//! Runner plumbing shared by the test and bench binaries: one child process run under a deadline,
//! and one sorted file walk.

pub mod process;
#[cfg(feature = "verdict")]
pub mod verdict;
pub mod walk;
