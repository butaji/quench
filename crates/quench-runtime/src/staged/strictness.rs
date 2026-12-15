//! The strictness of the code a store or a binding operation runs in, as a type: a function's strictness is
//! fixed at compile time, so the instance that runs it names its marker and the code tests `S::STRICT`
//! (a constant of the instance) rather than a `strict` flag passed at run time.

/// A strictness marker: `STRICT` is whether the code is strict.
pub trait Strictness {
    const STRICT: bool;
}

/// Strict code (a `"use strict"` body, a class body, a module).
pub struct Strict;

/// Sloppy code.
pub struct Sloppy;

impl Strictness for Strict {
    const STRICT: bool = true;
}

impl Strictness for Sloppy {
    const STRICT: bool = false;
}
