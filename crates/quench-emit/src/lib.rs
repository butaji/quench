//! The Quench runtime's Cranelift builder. A hand-built Cranelift instruction (`ins()`) compiles
//! only in this crate: `Builder` is the one function builder, opaque to every other crate, and the
//! machine traits of `quench_runtime::staged::machine` are how a tier emits code through it.
//! Cranelift's frontend is a dependency of this crate alone.

mod builder;
pub mod call_signature;
pub mod jit_backend;
pub mod machine;
pub mod regions;
pub mod types;

pub use builder::{Builder, EXCEPTION_PAYLOADS};
/// The SSA context a builder runs in, and the SSA variables a tier declares on it.
pub use cranelift_frontend::{FunctionBuilderContext, Variable};

/// The Cranelift data the compiled tiers name: IR, ISA, entities, relocations and the inliner.
/// The instruction cursor is not re-exported, so no crate outside this one can build an
/// instruction by hand.
pub mod codegen {
    pub use cranelift_codegen::{
        Context, RelocTarget, binemit, control, entity, flowgraph, inline, ir, isa,
    };
}
