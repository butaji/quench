//! Representation as a fact (new core). A value's representation is a fact of the block that
//! holds it, not a tag it carries: a slot, register or array part whose representation is
//! proven stores the raw word (unboxed `i64`, `f64`, `bool`, reference), and only a slot whose
//! representation is `Repr::Any` stores a boxed word. Layouts (`layout`) are interned facts:
//! a table's slot representations and array part kind, with transitions; a layout change that
//! widens a representation retires the dependents of the layout it leaves (`deps`), so code
//! specialized on a layout never checks it.

pub mod deps;
pub mod layout;
pub mod lattice;
pub mod site;
pub mod sparse;
pub mod table;
pub mod word;

pub use lattice::Repr;
