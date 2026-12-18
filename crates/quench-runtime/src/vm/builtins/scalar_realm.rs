//! Small realm used by scalar entry programs.

use super::*;

impl Vm {
    /// Installs the core intrinsics and the native Number global for scalar programs.
    ///
    /// The Node host provides `process.argv` and `console` at the host edge. This is for a
    /// verified program with no imports or exports that calls the Number constructor on values.
    pub(crate) fn install_scalar_realm(
        &mut self,
        program: &ResidualProgram,
    ) -> Result<(), JsError> {
        self.install_builtins(program, RealmScope::Core)?;
        let number = self.named_native_in(
            Native::Number,
            Value::NULL,
            None,
            crate::vm::static_atoms::static_atom!("Number"),
        )?;
        self.global(
            program,
            crate::vm::native_rows::Holder::NumberConstructor.global_name(),
            number,
        )
    }
}
