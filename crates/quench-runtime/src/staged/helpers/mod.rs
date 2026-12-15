//! The helpers a miss chain (`miss_projection!`'s `chain [ … ]`) is written from, each one staged row
//! over `Stage`, so a chain is the composition of rows that every tier also runs.
//!
//! API note: each chain step names the staged row it calls.
//!
//! | Chain step                                   | Staged row the chain calls                                  |
//! |----------------------------------------------|-------------------------------------------------------------|
//! | `when TEST => exit [REASON]`                 | `stage.guard(TEST, miss)?` (`Stage::guard`; `guard.rs` rows)  |
//! | `when TEST => sibling!(H)`                   | `if TEST { return H(stage, …) }` (a plain call; a word arm uses `Stage::choose`) |
//! | `when TEST => requicken ROW, RULE then exit` | `requicken::Requicken::requicken(record, ROW, RULE, miss)?`, then exit |
//! | `… then resume` / `… then sibling!(H)`       | the same `requicken`, then the general step or `H`            |
//! | `let PAT = step EXPR;`                       | `let PAT = row(stage, …)`: the named row's value               |
//! | `let PAT = EXPR, else sibling!(H)\|exit\|general` | a `guard.rs` row returning `Option<T>`: `let Some(PAT) = row(..) else { … }` |
//! | `step EXPR;`                                 | `row(stage, …);` (the result discarded)                         |
//! | `let PAT = EXPR;`                            | `let PAT = EXPR;` (a word or fact the chain already holds)      |
//! | `sibling!(H)` (final)                        | `H(stage, …)`: a sibling is a plain generic call                 |
//! | `exit [REASON]`                              | `return Err(miss)`-style leave through `S::Miss`                 |
//!
//! The predicates a chain's `when TEST` reads are inventoried in `predicates.rs`: a predicate with a
//! staged row names it there, and the interpreter's wrapper (`concrete_*`) is the one Concrete body.
//!
//! Every projection implements `Requicken` (`requicken_trait.rs`): the interpreter chooses its `Record` and body
//! and rewrites; a compiled tier (Emit, the stencil stage) never rewrites and returns `None` through its miss edge.

#[cfg(not(stencil_build))]
pub mod predicates;
pub mod call_outcome;
pub mod requicken_trait;
#[cfg(not(stencil_build))]
pub mod requicken;
pub mod sibling;
