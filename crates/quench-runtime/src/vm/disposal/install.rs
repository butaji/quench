//! Installs the DisposableStack and AsyncDisposableStack constructors, prototypes and accessors.

use super::*;

impl Vm {
    pub(super) fn install_sync_disposable_stack(
        &mut self,
        p: &ResidualProgram,
        global: Value,
        object_prototype: Value,
        disposable_stack: Value,
    ) -> Result<(), JsError> {
        let constructor = disposable_stack;
        let prototype = self
            .core
            .heap
            .alloc_object(Self::empty_object(object_prototype));
        self.set_builtin_value_named(prototype, "constructor", constructor)?;
        self.install_sync_disposable_stack_methods(p, prototype)?;
        self.install_builtin_to_string_tag(prototype, "DisposableStack")?;
        self.install_sync_disposed_getter(prototype)?;
        self.set_named(p, constructor, "prototype", prototype)?;
        let prototype_atom = self.prototype_atom();
        self.set_property_attributes(
            constructor,
            PropertyKey::string(prototype_atom),
            PropertyAttributes {
                writable: false,
                enumerable: false,
                configurable: false,
                accessor: false,
                getter: None,
                setter: None,
            },
        );
        self.set_builtin_function_name(constructor, "DisposableStack")?;
        self.set_builtin_value_named(global, "DisposableStack", constructor)?;
        Ok(())
    }

    fn install_sync_disposable_stack_methods(
        &mut self,
        p: &ResidualProgram,
        prototype: Value,
    ) -> Result<(), JsError> {
        for (name, native) in [
            ("use", Native::DisposableStackUse),
            ("adopt", Native::DisposableStackAdopt),
            ("defer", Native::DisposableStackDefer),
            ("move", Native::DisposableStackMove),
            ("dispose", Native::DisposableStackDispose),
            ("useAsync", Native::DisposableStackUseAsync),
            ("disposeAsync", Native::DisposableStackDisposeAsync),
        ] {
            self.set_builtin_named(p, prototype, name, native)?;
        }
        self.install_dispose_method(
            p,
            prototype,
            WellKnownSymbol::Dispose,
            Native::DisposableStackDispose,
        )?;
        self.install_dispose_method(
            p,
            prototype,
            WellKnownSymbol::AsyncDispose,
            Native::DisposableStackDisposeAsync,
        )?;
        self.install_disposal_completion_methods(prototype)
    }

    /// The internal `\0quench:` methods that dispose a stack with a given completion.
    fn install_disposal_completion_methods(&mut self, prototype: Value) -> Result<(), JsError> {
        let dispose = self.native_value(Native::DisposableStackDisposeWithCompletion);
        self.set_builtin_value_named(prototype, "\0quench:disposeWithCompletion", dispose)?;
        let dispose_async = self.native_value(Native::DisposableStackDisposeAsyncWithCompletion);
        self.set_builtin_value_named(
            prototype,
            "\0quench:disposeAsyncWithCompletion",
            dispose_async,
        )
    }

    fn install_sync_disposed_getter(&mut self, prototype: Value) -> Result<(), JsError> {
        let disposed = self.native_value(Native::DisposableStackDisposed);
        let disposed_atom = self.intern_atom("disposed");
        self.set_builtin_function_name(disposed, "get disposed")?;
        self.set_builtin_value_named(prototype, "disposed", disposed)?;
        self.set_property_attributes(
            prototype,
            PropertyKey::string(disposed_atom),
            PropertyAttributes {
                writable: false,
                enumerable: false,
                configurable: true,
                accessor: true,
                getter: Some(disposed),
                setter: None,
            },
        );
        Ok(())
    }

    fn install_dispose_method(
        &mut self,
        p: &ResidualProgram,
        prototype: Value,
        well_known: WellKnownSymbol,
        native: Native,
    ) -> Result<(), JsError> {
        if let Some(symbol) = self.atom_state.well_known_symbols.get(well_known) {
            let method = self.native_value(native);
            self.set_index(p, prototype, symbol, method)?;
            self.set_property_attributes(
                prototype,
                PropertyKey::symbol(symbol),
                PropertyAttributes {
                    writable: true,
                    enumerable: false,
                    configurable: true,
                    accessor: false,
                    getter: None,
                    setter: None,
                },
            );
        }
        Ok(())
    }

    pub(super) fn install_async_disposable_stack(
        &mut self,
        p: &ResidualProgram,
        global: Value,
        object_prototype: Value,
        async_disposable_stack: Value,
    ) -> Result<(), JsError> {
        let constructor = async_disposable_stack;
        let prototype = self
            .core
            .heap
            .alloc_object(Self::empty_object(object_prototype));
        self.install_async_disposable_stack_methods(p, prototype)?;
        self.set_builtin_value_named(prototype, "constructor", constructor)?;
        self.install_builtin_to_string_tag(prototype, "AsyncDisposableStack")?;
        self.install_dispose_method(
            p,
            prototype,
            WellKnownSymbol::AsyncDispose,
            Native::AsyncDisposableStackDisposeAsync,
        )?;
        self.install_async_disposed_getter(p, prototype)?;
        self.set_builtin_value_named(constructor, "prototype", prototype)?;
        let prototype_atom = self.prototype_atom();
        self.set_property_attributes(
            constructor,
            PropertyKey::string(prototype_atom),
            PropertyAttributes {
                writable: false,
                enumerable: false,
                configurable: false,
                accessor: false,
                getter: None,
                setter: None,
            },
        );
        self.set_builtin_function_name(constructor, "AsyncDisposableStack")?;
        self.set_builtin_value_named(global, "AsyncDisposableStack", constructor)
    }

    fn install_async_disposable_stack_methods(
        &mut self,
        p: &ResidualProgram,
        prototype: Value,
    ) -> Result<(), JsError> {
        for (name, native) in [
            ("use", Native::AsyncDisposableStackUse),
            ("adopt", Native::AsyncDisposableStackAdopt),
            ("defer", Native::AsyncDisposableStackDefer),
            ("move", Native::AsyncDisposableStackMove),
            ("disposeAsync", Native::AsyncDisposableStackDisposeAsync),
        ] {
            self.set_builtin_named(p, prototype, name, native)?;
        }
        Ok(())
    }

    fn install_async_disposed_getter(
        &mut self,
        p: &ResidualProgram,
        prototype: Value,
    ) -> Result<(), JsError> {
        let disposed = self.native_value(Native::AsyncDisposableStackDisposed);
        let disposed_atom = self.intern_atom("disposed");
        self.set_named(p, prototype, "disposed", disposed)?;
        self.set_property_attributes(
            prototype,
            PropertyKey::string(disposed_atom),
            PropertyAttributes {
                writable: false,
                enumerable: false,
                configurable: true,
                accessor: true,
                getter: Some(disposed),
                setter: None,
            },
        );
        self.set_builtin_function_name(disposed, "get disposed")?;
        Ok(())
    }
}
