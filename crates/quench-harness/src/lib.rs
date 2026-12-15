//! Runner plumbing shared by the test and bench binaries: one child process run under a deadline,
//! and one sorted file walk.

pub mod process;
pub mod walk;
