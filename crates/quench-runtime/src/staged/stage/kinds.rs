//! The kinds a Stage's effectful primitives name: what a call invokes and what an allocation makes. Data, so an
//! analysis instance and the cost model read them as the row's declaration.

/// What `Stage::call` invokes: guest code, a host function, or a runtime helper that runs no guest code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CallKind {
    Guest,
    Host,
    Helper,
}

/// What `Stage::allocate` makes: one object record, or element, text or cell storage.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AllocKind {
    Record,
    Storage,
}
