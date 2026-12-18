//! Installs the DisposableStack and AsyncDisposableStack constructors, prototypes and accessors.

use super::*;

impl Vm {
    pub(in crate::vm) fn install_sync_disposable_stack(
        &mut self,
        p: &ResidualProgram,
        global: Value,
        object_prototype: Value,
        disposable_stack: Value,
    ) -> Result<Value, JsError> {
        let constructor = disposable_stack;
        let prototype = self.heap.alloc_object(Self::empty_object(object_prototype));
        self.set_builtin_value_named(prototype, crate::vm::static_atoms::static_atom!("constructor"), constructor)?;
        self.install_sync_disposable_stack_methods(p, prototype)?;
        self.install_builtin_to_string_tag(prototype, "DisposableStack")?;
        self.install_native_getter(prototype, crate::vm::static_atoms::static_atom!("disposed"), Native::DisposableStackDisposed, None)?;
        self.set_frozen_prototype(constructor, prototype)?;
        self.set_builtin_function_name(constructor, crate::vm::static_atoms::static_atom!("DisposableStack"))?;
        self.set_builtin_value_named(global, crate::vm::static_atoms::static_atom!("DisposableStack"), constructor)?;
        Ok(prototype)
    }

    fn install_sync_disposable_stack_methods(
        &mut self,
        p: &ResidualProgram,
        prototype: Value,
    ) -> Result<(), JsError> {
        for (name, native) in [
            (crate::vm::static_atoms::static_atom!("use"), Native::DisposableStackUse),
            (crate::vm::static_atoms::static_atom!("adopt"), Native::DisposableStackAdopt),
            (crate::vm::static_atoms::static_atom!("defer"), Native::DisposableStackDefer),
            (crate::vm::static_atoms::static_atom!("move"), Native::DisposableStackMove),
            (crate::vm::static_atoms::static_atom!("dispose"), Native::DisposableStackDispose),
            (crate::vm::static_atoms::static_atom!("useAsync"), Native::DisposableStackUseAsync),
            (crate::vm::static_atoms::static_atom!("disposeAsync"), Native::DisposableStackDisposeAsync),
        ] {
            self.set_builtin_named(p, prototype, name, native)?;
        }
        self.install_dispose_method(
            prototype,
            WellKnownSymbol::Dispose,
            Native::DisposableStackDispose,
        )?;
        self.install_dispose_method(
            prototype,
            WellKnownSymbol::AsyncDispose,
            Native::DisposableStackDisposeAsync,
        )?;
        self.install_disposal_completion_methods(prototype)
    }

    /// The internal `\0quench:` methods that dispose a stack with a given completion.
    fn install_disposal_completion_methods(&mut self, prototype: Value) -> Result<(), JsError> {
        let dispose = self.native_value(Native::DisposableStackDisposeWithCompletion);
        self.set_builtin_value_named(prototype, crate::vm::static_atoms::static_atom!("\0quench:disposeWithCompletion"), dispose)?;
        let dispose_async = self.native_value(Native::DisposableStackDisposeAsyncWithCompletion);
        self.set_builtin_value_named(
            prototype,
            crate::vm::static_atoms::static_atom!("\0quench:disposeAsyncWithCompletion"),
            dispose_async,
        )
    }

    fn install_dispose_method(
        &mut self,
        prototype: Value,
        well_known: WellKnownSymbol,
        native: Native,
    ) -> Result<(), JsError> {
        if let Some(symbol) = self.well_known_symbols.get(well_known) {
            let method = self.native_value(native);
            self.set_key_with_attributes(
                prototype,
                PropertyKey::symbol(symbol),
                method,
                PropertyAttributes::BUILTIN,
            )?;
        }
        Ok(())
    }

    pub(in crate::vm) fn install_async_disposable_stack(
        &mut self,
        p: &ResidualProgram,
        global: Value,
        object_prototype: Value,
        async_disposable_stack: Value,
    ) -> Result<Value, JsError> {
        let constructor = async_disposable_stack;
        let prototype = self.heap.alloc_object(Self::empty_object(object_prototype));
        self.install_async_disposable_stack_methods(p, prototype)?;
        self.set_builtin_value_named(prototype, crate::vm::static_atoms::static_atom!("constructor"), constructor)?;
        self.install_builtin_to_string_tag(prototype, "AsyncDisposableStack")?;
        self.install_dispose_method(
            prototype,
            WellKnownSymbol::AsyncDispose,
            Native::AsyncDisposableStackDisposeAsync,
        )?;
        self.install_native_getter(prototype, crate::vm::static_atoms::static_atom!("disposed"), Native::AsyncDisposableStackDisposed, None)?;
        self.set_frozen_prototype(constructor, prototype)?;
        self.set_builtin_function_name(constructor, crate::vm::static_atoms::static_atom!("AsyncDisposableStack"))?;
        self.set_builtin_value_named(global, crate::vm::static_atoms::static_atom!("AsyncDisposableStack"), constructor)?;
        Ok(prototype)
    }

    fn install_async_disposable_stack_methods(
        &mut self,
        p: &ResidualProgram,
        prototype: Value,
    ) -> Result<(), JsError> {
        for (name, native) in [
            (crate::vm::static_atoms::static_atom!("use"), Native::AsyncDisposableStackUse),
            (crate::vm::static_atoms::static_atom!("adopt"), Native::AsyncDisposableStackAdopt),
            (crate::vm::static_atoms::static_atom!("defer"), Native::AsyncDisposableStackDefer),
            (crate::vm::static_atoms::static_atom!("move"), Native::AsyncDisposableStackMove),
            (crate::vm::static_atoms::static_atom!("disposeAsync"), Native::AsyncDisposableStackDisposeAsync),
        ] {
            self.set_builtin_named(p, prototype, name, native)?;
        }
        Ok(())
    }
}
