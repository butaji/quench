//! The code generator's entities a driver names: values, blocks, types, signatures, declarations.
pub use quench_emit::codegen::ir::immediates::Imm64;
pub use quench_emit::codegen::ir::{
    AbiParam, Block, BlockArg, ExtFuncData, ExternalName, FuncRef, Function, GlobalValue,
    GlobalValueData, Signature, StackSlot, StackSlotData, StackSlotKind, Type, UserExternalName,
    UserFuncName, Value, types,
};
pub use quench_emit::codegen::isa::{CallConv, TargetFrontendConfig, TargetIsa};
