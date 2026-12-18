//! The new Quench core: three concepts and a tiny kernel.
//!
//! * **Term** (`term`): code, data and control are one hash-consed, homoiconic term. A block
//!   is a term; a residual is the same term with more facts; a captured continuation is the
//!   rest of a term (`eval`).
//! * **Fact** (`fact`): anything known about a term (type, binding time, representation,
//!   lifetime, cost). Facts live in lattices declared as data, only rise, and retire their
//!   dependents reactively when they rise.
//! * **Rule** (`rule`): pattern + fact guard + replacement. Macros, PE steps, optimizations,
//!   lowering and printers are all rules, run by one rewrite engine.
//!
//! The kernel (`kernel`) is the only code outside the DSL: words and memory, term construct
//! and match, continuation capture and resume, fact assert and retire, and the printer hook.
//! Each primitive carries a fact signature and effects as data. Everything else (the
//! interpreter, the partial evaluator, languages, builtins) is written in the DSL (`dsl/`),
//! read by `read`.
//!
//! Representation (`repr`) and lifetime (`lifetime`) are facts too: value words, layouts,
//! regions, escape and barriers.
//!
//! Spec: Linear "Quench new core spec (v2-experimental)", decisions 10-21.
#![feature(explicit_tail_calls, rust_preserve_none_cc)]
#![allow(incomplete_features)]

pub mod term;
pub mod read;
pub mod fact;
pub mod rule;
pub mod kernel;
pub mod calibrate;
pub mod cost;
pub mod domain;
pub mod heap;
mod rows;
mod words;
pub mod eval;
pub mod repr;
pub mod lifetime;
pub mod dsl;
mod dsl_manifest;
pub mod residual;
pub mod trace;
pub mod pipeline;
pub mod image;
pub mod qc;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod interp_tests;
#[cfg(test)]
mod domain_tests;
mod fact_rows;
#[cfg(test)]
mod fact_tests;
