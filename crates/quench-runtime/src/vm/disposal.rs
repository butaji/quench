use super::property_key::PropertyKey;

#[path = "disposal/async_disposal.rs"]
mod async_disposal;
#[path = "disposal/async_iterator.rs"]
mod async_iterator;
#[path = "disposal/install.rs"]
mod install;
#[path = "disposal/stack_ops.rs"]
mod stack_ops;

const ENTRIES: &str = "\0quench:disposable-stack:entries";
const DISPOSED: &str = "\0quench:disposable-stack:disposed";
const ASYNC_STACK: &str = "\0quench:disposable-stack:async";
const ASYNC_DISPOSAL_ENTRIES_SLOT: usize = 0;
const ASYNC_DISPOSAL_CURSOR_SLOT: usize = 1;
const ASYNC_DISPOSAL_COMPLETION_SLOT: usize = 2;
const ASYNC_DISPOSAL_RESULT_SLOT: usize = 3;
const DISPOSAL_ENTRY_CALLBACK_SLOT: usize = 0;
const DISPOSAL_ENTRY_RECEIVER_SLOT: usize = 1;
const DISPOSAL_ENTRY_MODE_SLOT: usize = 2;
const DISPOSAL_ENTRY_AWAIT_RESULT_SLOT: usize = 3;
const DISPOSAL_USE_MODE: i32 = 0;
const DISPOSAL_ADOPT_MODE: i32 = 1;
const DISPOSAL_DEFER_MODE: i32 = 2;
const DISPOSAL_AWAIT_MODE: i32 = 3;
const DISPOSAL_ASYNC_FROM_SYNC_MODE: i32 = 4;
const DISPOSAL_INVALID_MODE: i32 = -1;

/// One resource a stack holds: what to call, the value it receives, how to call it, and whether
/// its result is awaited.
#[derive(Clone, Copy)]
struct DisposalEntry {
    callback: Value,
    receiver: Value,
    mode: i32,
    await_result: bool,
}

/// A receiver check a disposal native applies, in order, before its operation.
#[derive(Clone, Copy)]
enum DisposalReceiver {
    Stack,
    Sync,
    Async,
    Open,
}

/// The `length` of `DisposableStack.prototype.adopt` and its async form: the value and its
/// disposal callback.
const ADOPT_LENGTH: f64 = 2.0;

pub(super) const fn disposal_native_length(native: Native) -> Option<f64> {
    Some(match native {
        Native::DisposableStack | Native::AsyncDisposableStack => 0.0,
        Native::DisposableStackUse | Native::DisposableStackDefer => 1.0,
        Native::DisposableStackAdopt => ADOPT_LENGTH,
        Native::DisposableStackMove
        | Native::DisposableStackDispose
        | Native::DisposableStackDisposed
        | Native::AsyncDisposableStackMove
        | Native::AsyncDisposableStackDisposeAsync
        | Native::AsyncDisposableStackDisposed => 0.0,
        Native::AsyncDisposableStackUse
        | Native::AsyncDisposableStackDefer
        | Native::DisposableStackUseAsync => 1.0,
        Native::AsyncDisposableStackAdopt => ADOPT_LENGTH,
        Native::DisposableStackDisposeAsync => 0.0,
        _ => return None,
    })
}

/// The receiver checks a disposal native runs, in order, before its operation.
const fn disposal_receiver_requirements(native: Native) -> &'static [DisposalReceiver] {
    match native {
        Native::DisposableStack
        | Native::AsyncDisposableStack
        | Native::AsyncDisposableStackDisposeAsync
        | Native::AsyncIteratorDispose
        | Native::AsyncIteratorDisposeFulfilled
        | Native::DisposableStackAsyncDisposalFulfilled
        | Native::DisposableStackAsyncDisposalRejected => &[],
        Native::AsyncDisposableStackDisposed | Native::AsyncDisposableStackMove => {
            &[DisposalReceiver::Async]
        }
        Native::DisposableStackDisposed
        | Native::DisposableStackMove
        | Native::DisposableStackDispose => &[DisposalReceiver::Sync],
        Native::DisposableStackDisposeAsync
        | Native::DisposableStackDisposeWithCompletion
        | Native::DisposableStackDisposeAsyncWithCompletion => &[DisposalReceiver::Stack],
        Native::DisposableStackUse
        | Native::DisposableStackAdopt
        | Native::DisposableStackDefer => &[DisposalReceiver::Sync, DisposalReceiver::Open],
        Native::AsyncDisposableStackUse
        | Native::AsyncDisposableStackAdopt
        | Native::AsyncDisposableStackDefer => &[DisposalReceiver::Async, DisposalReceiver::Open],
        _ => &[DisposalReceiver::Open],
    }
}

fn is_nullish(value: Value) -> bool {
    value.is_null() || value.is_undefined()
}

fn argument_or_undefined(args: &[Value], index: usize) -> Value {
    args.get(index).copied().unwrap_or(Value::UNDEFINED)
}

impl Vm {
    pub(super) fn is_disposal_native(native: Native) -> bool {
        matches!(
            native,
            Native::DisposableStack
                | Native::AsyncDisposableStack
                | Native::AsyncDisposableStackUse
                | Native::AsyncDisposableStackAdopt
                | Native::AsyncDisposableStackDefer
                | Native::AsyncDisposableStackMove
                | Native::AsyncDisposableStackDisposeAsync
                | Native::AsyncDisposableStackDisposed
                | Native::DisposableStackMove
                | Native::DisposableStackDisposed
                | Native::DisposableStackUse
                | Native::DisposableStackAdopt
                | Native::DisposableStackDefer
                | Native::DisposableStackDispose
                | Native::DisposableStackUseAsync
                | Native::DisposableStackDisposeAsync
                | Native::DisposableStackDisposeWithCompletion
                | Native::DisposableStackDisposeAsyncWithCompletion
                | Native::DisposableStackAsyncDisposalFulfilled
                | Native::DisposableStackAsyncDisposalRejected
                | Native::AsyncIteratorDispose
                | Native::AsyncIteratorDisposeFulfilled
        )
    }

    /// DisposableStack and AsyncDisposableStack for the realm of `global`, whose
    /// `Object.prototype` is `object_prototype`.
    pub(super) fn install_disposable_stacks(
        &mut self,
        p: &ResidualProgram,
        global: Value,
        object_prototype: Value,
        disposable_stack: Value,
        async_disposable_stack: Value,
    ) -> Result<(), JsError> {
        self.install_sync_disposable_stack(p, global, object_prototype, disposable_stack)?;
        self.install_async_disposable_stack(p, global, object_prototype, async_disposable_stack)
    }

    pub(super) fn construct_disposable_stack_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        new_target: Value,
    ) -> Result<Value, JsError> {
        let prototype = self.constructed_stack_prototype(p, native, new_target)?;
        self.alloc_disposal_stack(
            prototype,
            Vec::new(),
            native == Native::AsyncDisposableStack,
        )
    }

    /// The prototype a stack built for `new_target` gets: its own, else its realm's, else the
    /// constructor's.
    fn constructed_stack_prototype(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        new_target: Value,
    ) -> Result<Value, JsError> {
        let constructor = self.native_value(native);
        let prototype_atom = self.prototype_atom();
        let candidate = self.constructor_prototype_value(p, new_target)?;
        if self.object_data(candidate).is_some() {
            return Ok(candidate);
        }
        let realm = self
            .heap
            .function(new_target)
            .map_or(self.realm.globals, |function| self.record_realm(function));
        let constructor_name = if native == Native::AsyncDisposableStack {
            "AsyncDisposableStack"
        } else {
            "DisposableStack"
        };
        let constructor_atom = self.intern_atom(constructor_name);
        let realm_constructor = self.get_property(p, realm, constructor_atom)?;
        let realm_prototype = self.get_property(p, realm_constructor, prototype_atom)?;
        if self.object_data(realm_prototype).is_some() {
            return Ok(realm_prototype);
        }
        Ok(self
            .own_property(constructor, prototype_atom)
            .unwrap_or(self.proto.object))
    }

    /// A stack object holding `entries`, not disposed, marked async or sync.
    fn alloc_disposal_stack(
        &mut self,
        prototype: Value,
        entries: impl Into<crate::heap::ArrayElements>,
        async_stack: bool,
    ) -> Result<Value, JsError> {
        let stack = self.heap.alloc_object(Self::empty_object(prototype));
        let root = self.heap.root(stack);
        let entries = self.heap.alloc_new_array(
            Self::empty_object(self.proto.array),
            entries,
        );
        let entries_atom = self.intern_atom(ENTRIES);
        let disposed_atom = self.intern_atom(DISPOSED);
        self.set_property(stack, entries_atom, entries)?;
        self.set_property(stack, disposed_atom, Value::FALSE)?;
        let async_atom = self.intern_atom(ASYNC_STACK);
        self.set_property(stack, async_atom, Value::boolean(async_stack))?;
        self.heap.release_root(root);
        Ok(stack)
    }

    pub(super) fn call_disposal_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        self.require_disposal_receiver(p, native, this)?;
        if let Some(value) = self.call_stack_query_native(p, native, this)? {
            return Ok(value);
        }
        if let Some(value) = self.call_stack_entry_native(p, native, this, args)? {
            return Ok(value);
        }
        if let Some(value) = self.call_disposal_dispose_native(p, native, this, args)? {
            return Ok(value);
        }
        Err(JsError("invalid disposal native".into()))
    }

    fn require_disposal_receiver(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
    ) -> Result<(), JsError> {
        for receiver in disposal_receiver_requirements(native) {
            self.require_receiver(p, this, *receiver)?;
        }
        Ok(())
    }

    fn require_receiver(
        &mut self,
        p: &ResidualProgram,
        stack: Value,
        receiver: DisposalReceiver,
    ) -> Result<(), JsError> {
        match receiver {
            DisposalReceiver::Stack => self.require_stack(p, stack),
            DisposalReceiver::Sync => self.require_sync_stack(p, stack),
            DisposalReceiver::Async => self.require_async_stack(p, stack),
            DisposalReceiver::Open => self.require_open_stack(p, stack),
        }
    }

    fn call_stack_query_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
    ) -> Result<Option<Value>, JsError> {
        let value = match native {
            Native::DisposableStack => {
                return Err(JsError("DisposableStack constructor requires new".into()));
            }
            Native::AsyncDisposableStack => {
                return Err(JsError(
                    "AsyncDisposableStack constructor requires new".into(),
                ));
            }
            Native::AsyncDisposableStackDisposed | Native::DisposableStackDisposed => {
                self.stack_disposed(this)?
            }
            Native::AsyncIteratorDispose => self.async_iterator_dispose(p, this)?,
            Native::AsyncIteratorDisposeFulfilled => Value::UNDEFINED,
            _ => return Ok(None),
        };
        Ok(Some(value))
    }

    fn call_stack_entry_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Option<Value>, JsError> {
        match native {
            Native::AsyncDisposableStackUse | Native::DisposableStackUseAsync => {
                self.stack_use_async(p, this, args).map(Some)
            }
            Native::DisposableStackUse => self.stack_use(p, this, args).map(Some),
            Native::AsyncDisposableStackAdopt => self.stack_adopt(p, this, args, true).map(Some),
            Native::DisposableStackAdopt => self.stack_adopt(p, this, args, false).map(Some),
            Native::AsyncDisposableStackDefer => self.stack_defer(p, this, args, true).map(Some),
            Native::DisposableStackDefer => self.stack_defer(p, this, args, false).map(Some),
            Native::AsyncDisposableStackMove => self.stack_move(p, this, true).map(Some),
            Native::DisposableStackMove => self.stack_move(p, this, false).map(Some),
            _ => Ok(None),
        }
    }

    fn call_disposal_dispose_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Option<Value>, JsError> {
        match native {
            Native::AsyncDisposableStackDisposeAsync => {
                self.stack_dispose_async_native(p, this).map(Some)
            }
            Native::DisposableStackDispose => self.stack_dispose(p, this).map(Some),
            Native::DisposableStackDisposeAsync => self.stack_dispose_async(p, this).map(Some),
            Native::DisposableStackDisposeWithCompletion => self
                .stack_dispose_with_completion(p, this, argument_or_undefined(args, 0))
                .map(Some),
            Native::DisposableStackDisposeAsyncWithCompletion => self
                .stack_dispose_async_with_completion(p, this, argument_or_undefined(args, 0))
                .map(Some),
            Native::DisposableStackAsyncDisposalFulfilled
            | Native::DisposableStackAsyncDisposalRejected => {
                self.async_disposal_settled(p, native, args).map(Some)
            }
            _ => Ok(None),
        }
    }

    fn require_stack(&mut self, p: &ResidualProgram, stack: Value) -> Result<(), JsError> {
        if self.heap.object_record(stack).is_none() {
            return Err(self.type_error(p, "DisposableStack receiver is invalid".into()));
        }
        let entries = self
            .lookup_atom(ENTRIES)
            .and_then(|atom| self.own_property(stack, atom))
            .filter(|value| self.heap.array(*value).is_some());
        let async_marker = self
            .lookup_atom(ASYNC_STACK)
            .and_then(|atom| self.own_property(stack, atom));
        if entries.is_none() || async_marker.is_none() {
            return Err(self.type_error(p, "DisposableStack receiver is invalid".into()));
        }
        Ok(())
    }

    fn require_async_stack(&mut self, p: &ResidualProgram, stack: Value) -> Result<(), JsError> {
        self.require_stack(p, stack)?;
        let async_stack = self
            .lookup_atom(ASYNC_STACK)
            .and_then(|atom| self.own_property(stack, atom))
            .is_some_and(|value| self.truthy(value));
        if async_stack {
            Ok(())
        } else {
            Err(self.type_error(p, "AsyncDisposableStack receiver is invalid".into()))
        }
    }

    fn require_sync_stack(&mut self, p: &ResidualProgram, stack: Value) -> Result<(), JsError> {
        self.require_stack(p, stack)?;
        let async_stack = self
            .lookup_atom(ASYNC_STACK)
            .and_then(|atom| self.own_property(stack, atom))
            .is_some_and(|value| self.truthy(value));
        if async_stack {
            Err(self.type_error(p, "DisposableStack receiver is invalid".into()))
        } else {
            Ok(())
        }
    }

    fn require_open_stack(&mut self, p: &ResidualProgram, stack: Value) -> Result<(), JsError> {
        self.require_stack(p, stack)?;
        let disposed = self
            .lookup_atom(DISPOSED)
            .and_then(|atom| self.own_property(stack, atom))
            .is_some_and(|value| self.truthy(value));
        if disposed {
            return Err(self.reference_error(p, "DisposableStack is already disposed".into()));
        }
        Ok(())
    }

    fn stack_disposed(&mut self, stack: Value) -> Result<Value, JsError> {
        let atom = self.intern_atom(DISPOSED);
        Ok(self
            .own_property(stack, atom)
            .filter(|value| self.truthy(*value))
            .map_or(Value::FALSE, |_| Value::TRUE))
    }

    /// The entry of a disposal resource object, `None` when it is not one.
    fn disposal_entry(&self, entry: Value) -> Option<DisposalEntry> {
        let elements = self.heap.array_elements(entry)?;
        Some(DisposalEntry {
            callback: elements
                .get(self.heap.element_arena(), DISPOSAL_ENTRY_CALLBACK_SLOT)
                .unwrap_or(Value::UNDEFINED),
            receiver: elements
                .get(self.heap.element_arena(), DISPOSAL_ENTRY_RECEIVER_SLOT)
                .unwrap_or(Value::UNDEFINED),
            mode: elements
                .get(self.heap.element_arena(), DISPOSAL_ENTRY_MODE_SLOT)
                .and_then(|value| value.as_int())
                .unwrap_or(DISPOSAL_INVALID_MODE),
            await_result: elements
                .get(self.heap.element_arena(), DISPOSAL_ENTRY_AWAIT_RESULT_SLOT)
                .is_some_and(|value| self.truthy(value)),
        })
    }

    /// Calls a sync resource. The outer error is an invalid entry, which aborts disposal; the inner
    /// one is what the call throws, which becomes the completion.
    fn call_sync_disposal_entry(
        &mut self,
        p: &ResidualProgram,
        entry: DisposalEntry,
    ) -> Result<Result<Value, JsError>, JsError> {
        let outcome = match entry.mode {
            DISPOSAL_USE_MODE => self.call_value(p, entry.callback, entry.receiver, &[]),
            DISPOSAL_ADOPT_MODE => {
                self.call_value(p, entry.callback, Value::UNDEFINED, &[entry.receiver])
            }
            DISPOSAL_DEFER_MODE => self.call_value(p, entry.callback, Value::UNDEFINED, &[]),
            _ => return Err(JsError("DisposableStack entry mode is invalid".into())),
        };
        Ok(outcome)
    }

    /// The completion `error` leaves behind: it suppresses the one `prior` holds, if any.
    fn suppress_disposal_error(
        &mut self,
        p: &ResidualProgram,
        error: Value,
        prior: Option<Value>,
    ) -> Result<Value, JsError> {
        match prior {
            Some(suppressed) => {
                self.construct_error_native(p, Native::SuppressedError, &[error, suppressed])
            }
            None => Ok(error),
        }
    }
}
