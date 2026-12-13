//! Words an ahead-of-time image builds from a relocated symbol at run time, where a live
//! compile folds the symbol's value into the code.

/// The address of symbol `(namespace, key)`, as a 64-bit value built at `builder`.
pub fn symbol_address(
    builder: &mut cranelift_frontend::FunctionBuilder<'_>,
    namespace: u32,
    key: u32,
) -> cranelift_codegen::ir::Value {
    use quench_runtime::staged::machine::MachineAccess;
    let symbol = quench_runtime::vm::jit_backend::declare_symbol(builder.func, namespace, key);
    crate::compiled::emit_machine::raw(builder).symbol_address(quench_runtime::staged::machine::Staged::hand_emit(), symbol)
}
