use super::*;

/// The forwarding layers `Vm::forwarded_call` peels from one call: an uncurried builtin is
/// two (its bound `call`, then `call`); more is left to the general call path, which needs
/// no bound since each layer there is a native call of its own.
const CALL_FORWARDING_DEPTH: usize = 4;

/// A bound function's bound arguments, then the call's, filled once on the native stack: no
/// heap allocation per call. The values are rooted as the callee's call roots them.
pub(super) fn bound_then(bound: &[Value], args: &[Value]) -> smallvec::SmallVec<[Value; 8]> {
    let mut combined = smallvec::SmallVec::<[Value; 8]>::with_capacity(bound.len() + args.len());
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
        if data.has_side_descriptors() || self.shapes[data.shape() as usize].facts.slot_getters() {
            return None;
        }
        let slot = self.shape_slot(data.shape(), atom)?;
        self.heap
            .property_get(data, slot)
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
                Some(FunctionRecord {
                    kind: FunctionKind::Native(Native::FunctionCall),
                    ..
                })
            ) {
                let this = args.first().copied().unwrap_or(Value::UNDEFINED);
                return self.call_value(p, receiver, this, args.get(1..).unwrap_or_default());
            }
            return self.call_value(p, target, receiver, args);
        }
        self.call_value(p, target, receiver, &bound_then(&bound_args, args))
    }

    /// The call a call of `callee` with `receiver` and `args` makes without an observable
    /// step of its own: a bound function without bound arguments calls its target with its
    /// bound `this` and the same arguments (ECMA-262 10.4.1.1), and `Function.prototype.call`
    /// calls its receiver with the first argument as `this` and the rest (20.2.3.3), so an
    /// uncurried builtin (`bind.bind(call)(f)`) calls `f`. `None` unless at least one such
    /// layer was peeled within `CALL_FORWARDING_DEPTH`; the target may still be anything,
    /// which the caller checks before making the call itself, and otherwise makes the
    /// original call.
    /// With `args` the caller owns (`SmallVec`), as an applied list's copied elements, a
    /// bound function's bound arguments lead the values it passes on (10.4.1.1); borrowed
    /// arguments (`&[Value]`) leave such a call to the original call.
    pub fn forwarded_call<A: ForwardedArgs>(
        &self,
        mut callee: Value,
        mut receiver: Value,
        mut args: A,
    ) -> Option<Forwarded<A>> {
        let mut through_call = false;
        for depth in 0..CALL_FORWARDING_DEPTH {
            match self.heap.function(callee) {
                Some(FunctionRecord {
                    kind: FunctionKind::Native(Native::FunctionBoundCall),
                    env,
                    ..
                }) => {
                    (callee, receiver) = self.peel_bound_layer(*env, &mut args)?;
                }
                Some(FunctionRecord {
                    kind: FunctionKind::Native(Native::FunctionCall),
                    ..
                }) => {
                    through_call |= depth == 0;
                    (callee, receiver) = (receiver, args.shift());
                }
                record => {
                    let kind = record.map(|record| record.kind);
                    return (depth != 0).then_some(Forwarded {
                        callee,
                        receiver,
                        args,
                        kind,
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
    /// environment object `Function.prototype.bind` made (`env`); `None` for any other.
    pub(super) fn bound_function_parts(
        &self,
        env: Value,
    ) -> Option<(Value, Value, std::borrow::Cow<'_, [Value]>)> {
        let (target, receiver, list) = self.bound_function_words(env)?;
        let arguments = Some(list)
            .filter(|list| !list.is_undefined())
            .and_then(|list| self.heap.array_elements(list))
            .map_or(std::borrow::Cow::Borrowed(&[][..]), |elements| {
                elements.as_slice()
            });
        Some((target, receiver, arguments))
    }

    /// The slots of a bound function's three words in `shape`'s layout: the layout
    /// `bound_parts_layout` keeps when it is `shape`'s, else found by name once per shape.
    fn bound_parts_slots(&self, shape: u32) -> Option<[u16; 3]> {
        match self.bound_parts_layout.get() {
            Some((layout, slots)) if layout == shape => Some(slots),
            _ => {
                let atoms = self.runtime_atoms;
                let slots = [atoms.bound_target, atoms.bound_this, atoms.bound_args].map(|atom| {
                    self.shape_slot(shape, atom)
                        .and_then(|slot| u16::try_from(slot).ok())
                });
                match slots {
                    [Some(target), Some(this), Some(args)]
                        if !self.shape_may_have_accessors(shape)
                            && !self.shape_is_dictionary(shape) =>
                    {
                        self.bound_parts_layout
                            .set(Some((shape, [target, this, args])));
                        Some([target, this, args])
                    }
                    _ => None,
                }
            }
        }
    }

    /// `bound_function_parts` as the three words the environment holds: the target, the bound
    /// `this` and the list of bound arguments (`undefined` for none), which `bind` made and no
    /// script can reach, so its elements never change. A call site may keep the words for a
    /// bound function it calls again (`LaneStack::bound_call`).
    pub fn bound_function_words(&self, env: Value) -> Option<(Value, Value, Value)> {
        let data = self.object_data(env)?;
        let shape = data.shape();
        // The environment's three slots, read through the layout its shape keeps for every
        // bound function (`bound_parts_layout`), found by name once per shape.
        let slots = self.bound_parts_slots(shape);
        let (target, receiver, arguments) = match slots {
            // SAFETY: the environment's shape is the layout's, outside dictionary storage, which
            // holds the three slots; nothing deletes a bound function's internal properties.
            Some([target, this, args]) => unsafe {
                (
                    self.heap.property_get_flat(data, usize::from(target)),
                    self.heap.property_get_flat(data, usize::from(this)),
                    Some(self.heap.property_get_flat(data, usize::from(args)))
                        .filter(|list| !list.is_undefined()),
                )
            },
            None => (
                self.own_property(env, self.runtime_atoms.bound_target)?,
                self.own_property(env, self.runtime_atoms.bound_this)
                    .unwrap_or(Value::UNDEFINED),
                self.own_property(env, self.runtime_atoms.bound_args),
            ),
        };
        Some((target, receiver, arguments.unwrap_or(Value::UNDEFINED)))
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
