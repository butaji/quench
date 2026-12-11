use super::*;

/// Compiles each recorded unit with `compiler`, splitting the compiled units from the deferred
/// syntax errors, in the units' order.
pub(super) fn compile_units(
    compiler: &mut NativeJsCompiler,
    keys: BTreeSet<NativeSourceKey>,
) -> Result<(Vec<CompiledSource>, Vec<DeferredSourceSyntaxError>), String> {
    let mut units = Vec::new();
    let mut syntax_errors = Vec::new();
    for key in keys {
        let compiled = if key.is_function_constructor() {
            compiler.compile_function_source(&key)
        } else {
            compiler
                .compile_source(&key)
                .map(NativeSourceCompilation::Program)
        }
        .map_err(|error| format!("{}: {error}", key.name()))?;
        match compiled {
            NativeSourceCompilation::Program(program) => {
                units.push(CompiledSource { key, program })
            }
            NativeSourceCompilation::SyntaxError(message) => {
                syntax_errors.push(DeferredSourceSyntaxError { key, message })
            }
        }
    }
    Ok((units, syntax_errors))
}
