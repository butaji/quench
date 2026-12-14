//! `sibling!(H)`: a sibling is the staged fn of another row, called on the same stage with the same
//! frame. It is a plain generic call (`h::<S>(stage, …)`), so it inlines into every tier that calls
//! the chain, and no table of sibling pointers or marker trait exists in the staged layer. The
//! interpreter's `sibling!` is a pointer dispatch to the same fn until its chain calls the fn directly.
