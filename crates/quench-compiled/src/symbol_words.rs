//! Words an ahead-of-time image builds from a relocated symbol at run time, where a live
//! compile folds the symbol's value into the code.

/// The address of symbol `(namespace, key)`, as a 64-bit value built at `builder`.
pub fn symbol_address(
    builder: &mut quench_emit::Builder<'_>,
    namespace: u32,
    key: u32,
) -> quench_emit::codegen::ir::Value {
    let symbol = builder.user_symbol(quench_emit::codegen::ir::UserExternalName::new(namespace, key), false);
    quench_runtime::staged::emitted_words::symbol_address(builder, symbol)
}
