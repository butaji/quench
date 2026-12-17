
use super::*;
use crate::heap::EnvironmentRead;

/// The forwarding layers `Vm::forwarded_call` peels from one call: an uncurried builtin is
/// two (its bound `call`, then `call`); more is left to the general call path, which needs
/// no bound since each layer there is a native call of its own.
const CALL_FORWARDING_DEPTH: usize = 4;

/// A bound function's bound arguments, then the call's, filled once on the native stack: no
/// heap allocation per call. The values are rooted as the callee's call roots them.
pub(super) fn bound_then(bound: &[Value], args: &[Value]) -> super::dispatch::ApplyValues {
    let mut combined = super::dispatch::ApplyValues::with_capacity(bound.len() + args.len());
    combined.extend_from_slice(bound);
    combined.extend_from_slice(args);
    combined
}

mod bind;

mod function_reflection;

impl Vm {
    pub(super) fn set_function_source(
        &mut self,
        function: Value,
        source: &str,
    ) -> Result<(), JsError> {
        let source_value = self.heap.alloc_string(source.into());
        self.set_function_source_value(function, source_value)
    }

    pub(super) fn set_function_source_value(
        &mut self,
        function: Value,
        source: Value,
    ) -> Result<(), JsError> {
        let source_atom = self.intern_atom("\0quench:function-source");
        self.set_property(function, source_atom, source)
    }

    /// The own data property `atom` of an ordinary object whose shape holds every own
    /// property's attributes and no getter (`Vm::plain_function_length`'s test): its value,
    /// read observing nothing. `None` for an accessor, an absent name or any other object.
    pub fn plain_own_data(&self, object: Value, atom: Atom) -> Option<Value> {
        let data = self.object_data(object)?;
        if data.has_side_descriptors(&self.heap.extras_arena) || self.shapes[data.shape().index()].facts.slot_getters() {
            return None;
        }
        let slot = self.shape_slot(data.shape(), atom)?;
        self.heap
            .property_get(data, slot.index())
            .filter(|value| !self.is_accessor_pair(data.shape(), *value))
    }

    pub(super) fn call_bound_function(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let env = self
            .active_native_env()
            .ok_or_else(|| JsError("invalid bound function".into()))?;
        let (target, receiver, bound_args) = self
            .bound_function_parts(env)
            .ok_or_else(|| JsError("invalid bound function".into()))?;
        if bound_args.is_empty() {
            // `Function.prototype.call` bound to a function, as Node's primordials uncurry every
            // method: the call is that function's, with the first argument as its receiver.
            if matches!(
                self.heap.function(target),
                Some(record) if matches!(record.kind(), FunctionKind::Native(Native::FunctionCall))
            ) {
                let this = args.first().copied().unwrap_or(Value::UNDEFINED);
                return self.call_value(p, receiver, this, args.get(1..).unwrap_or_default());
            }
            return self.call_value(p, target, receiver, args);
        }
        self.call_value(p, target, receiver, &bound_then(&bound_args, args))
    }

    /// The call a call of `callee` with `receiver` and `args` makes without an observable step
    /// of its own: a bound function calls its target with its bound `this` and values first
    /// (ECMA-262 10.4.1.1), and `Function.prototype.call` calls its receiver with the first
    /// argument as `this` (20.2.3.3). `None` unless such a layer was peeled within
    /// `CALL_FORWARDING_DEPTH`, which leaves the original call to the caller; borrowed arguments
    /// (`&[Value]`) leave a bound function's call to it too, an owned `SmallVec` takes its values.
    pub fn forwarded_call<A: ForwardedArgs>(
        &self,
        mut callee: Value,
        mut receiver: Value,
        mut args: A,
    ) -> Option<Forwarded<A>> {
        let mut through_call = false;
        for depth in 0..CALL_FORWARDING_DEPTH {
            match self.heap.function(callee) {
                Some(record)
                    if record.kind() == FunctionKind::Native(Native::FunctionBoundCall) =>
                {
                    (callee, receiver) = self.peel_bound_layer(record.env, &mut args)?;
                }
                Some(record) if record.kind() == FunctionKind::Native(Native::FunctionCall) =>
                {
                    through_call |= depth == 0;
                    (callee, receiver) = (receiver, args.shift());
                }
                record => {
                    return (depth != 0).then_some(Forwarded {
                        callee,
                        receiver,
                        args,
                        kind: record.map(|record| record.kind()),
                        through_call,
                    });
                }
            }
        }
        None
    }

    /// The target and bound `this` of the bound function whose environment is `env`, with its
    /// bound values leading `args`; `None` when `args` cannot hold them.
    fn peel_bound_layer<A: ForwardedArgs>(
        &self,
        env: Value,
        args: &mut A,
    ) -> Option<(Value, Value)> {
        let (target, this, bound) = self.bound_function_parts(env)?;
        args.prepend(&bound).then_some((target, this))
    }

    /// A plain call forwarding without an observable step of its own (`forwarded_call`) to a
    /// user function the loop pushes in place, with the forwarded receiver and arguments
    /// (`function_call_miss`): `f.call(thisArg, ...args)`, a bound function without bound arguments.
    #[inline(never)]
    pub(super) fn try_forwarded_user_call(
        &mut self,
        p: &ResidualProgram,
        f: usize,
        i: WideInstruction,
        pc: usize,
        callee: Value,
    ) -> Option<Result<StepResult, JsError>> {
        // Only a call passing a register window forwards its values (not `CallArray`'s array).
        if !matches!(
            i.op().immediate_layout(),
            crate::bytecode::ImmediateLayout::CallWindowWithEvalFlags
        ) {
            return None;
        }
        let window: *const [Value] = self.register_window(f, i.call_window());
        // SAFETY: the window lies in the caller frame, which callee setup only reads.
        let forwarded =
            self.forwarded_call(callee, self.read(f, i.register_c()), unsafe { &*window })?;
        let target = self.in_loop_call_target(p, forwarded.callee)?;
        self.push_in_loop_call(
            p,
            f,
            pc,
            target,
            forwarded.callee,
            forwarded.receiver,
            forwarded.args,
            i.result_register(),
        )
    }

    /// A bound function's target, bound `this` and bound arguments, read from the
    /// private native environment `Function.prototype.bind` made.
    pub(super) fn bound_function_parts(
        &self,
        env: Value,
    ) -> Option<(Value, Value, std::borrow::Cow<'_, [Value]>)> {
        let (target, receiver, list) = self.bound_function_words(env)?;
        let arguments = Some(list)
            .filter(|list| !list.is_undefined())
            .and_then(|list| self.heap.array_elements(list))
            .map_or(std::borrow::Cow::Borrowed(&[][..]), |elements| {
                elements.values_cow(&self.heap.element_arena)
            });
        Some((target, receiver, arguments))
    }

    /// The fixed capture tuple published by bind. Its environment is private, so
    /// a call site can retain the words without a shape or a property dependency.
    pub fn bound_function_words(&self, env: Value) -> Option<(Value, Value, Value)> {
        let run = self.heap.environment(env)?.slots;
        let [target, receiver, arguments] =
            [0, 1, 2].map(|slot| self.heap.environment_runs.owned(run, slot));
        Some((target?, receiver?, arguments?))
    }

    pub(super) fn bound_target(&self, env: Value) -> Option<Value> {
        self.bound_function_words(env).map(|(target, _, _)| target)
    }
}

/// `NativeFunction` source text (ECMA-262 20.2.3.5) for a builtin named `name`: the name
/// stands in the text only where it is an identifier, or a `get `/`set ` accessor's or a
/// well-known symbol's identifier member.
fn native_function_source(name: &str) -> String {
    let property_name = name
        .strip_prefix("get ")
        .or_else(|| name.strip_prefix("set "))
        .unwrap_or(name);
    let symbol_member = property_name
        .strip_prefix("[Symbol.")
        .and_then(|name| name.strip_suffix(']'));
    let source_name = if oxc_syntax::identifier::is_identifier_name(property_name)
        || symbol_member.is_some_and(oxc_syntax::identifier::is_identifier_name)
    {
        name
    } else {
        ""
    };
    format!("function {source_name}() {{ [native code] }}")
}

/// The call a forwarding call makes (`Vm::forwarded_call`), with the facts the walk read on
/// the way, so no caller reads them again.
pub struct Forwarded<A> {
    pub callee: Value,
    pub receiver: Value,
    pub args: A,
    /// The callee's kind; `None` for a callee that is no function.
    pub kind: Option<FunctionKind>,
    /// Whether the outermost layer was `Function.prototype.call`.
    pub through_call: bool,
}

/// The arguments a forwarded call passes on (`Vm::forwarded_call`).
pub(super) trait ForwardedArgs {
    /// Removes the first argument, `undefined` when there is none.
    fn shift(&mut self) -> Value;
    /// Puts `bound` before the arguments; `false` when this list cannot hold them.
    fn prepend(&mut self, bound: &[Value]) -> bool;
}

impl ForwardedArgs for &[Value] {
    #[inline]
    fn shift(&mut self) -> Value {
        let first = self.first().copied().unwrap_or(Value::UNDEFINED);
        *self = self.get(1..).unwrap_or_default();
        first
    }
    fn prepend(&mut self, bound: &[Value]) -> bool {
        bound.is_empty()
    }
}

/// A forwarded call's arguments read where the caller's window holds them until a bound
/// prefix must lead them, then filled once, prefix then window, into an owned list: no copy
/// of the window before the walk, and none moved again by the prepend.
pub enum WindowArgs<'a, const N: usize> {
    Window(&'a [Value]),
    Owned(smallvec::SmallVec<[Value; N]>),
}

impl<const N: usize> WindowArgs<'_, N> {
    /// The values as an owned list, copied out of the window where they still lie there.
    pub fn into_owned(self) -> smallvec::SmallVec<[Value; N]> {
        match self {
            Self::Window(window) => smallvec::SmallVec::from_slice(window),
            Self::Owned(values) => values,
        }
    }
}

impl<const N: usize> ForwardedArgs for WindowArgs<'_, N> {
    fn shift(&mut self) -> Value {
        match self {
            Self::Window(window) => window.shift(),
            Self::Owned(values) => values.shift(),
        }
    }
    fn prepend(&mut self, bound: &[Value]) -> bool {
        if bound.is_empty() {
            return true;
        }
        match self {
            Self::Window(window) => {
                let mut values = smallvec::SmallVec::with_capacity(bound.len() + window.len());
                values.extend_from_slice(bound);
                values.extend_from_slice(window);
                *self = Self::Owned(values);
                true
            }
            Self::Owned(values) => values.prepend(bound),
        }
    }
}

impl<const N: usize> ForwardedArgs for smallvec::SmallVec<[Value; N]> {
    fn shift(&mut self) -> Value {
        if self.is_empty() {
            Value::UNDEFINED
        } else {
            self.remove(0)
        }
    }
    fn prepend(&mut self, bound: &[Value]) -> bool {
        self.insert_many(0, bound.iter().copied());
        true
    }
}
