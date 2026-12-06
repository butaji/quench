//! Calls of one residual function: each call row's callee, decoded by its kind (`called`), and the call edges
//! of the builtins, Math functions and Number methods it reaches.
use super::*;

impl Emitter<'_, '_> {
    /// Notes a call the emitter makes at the instruction being emitted: the field table must kill at it.
    pub(in crate::aot::residual) fn note_call(&mut self) {
        // An allocation (a closure, an array, an object literal) runs no guest code and writes only what it makes.
        let allocates =
            quench_runtime::staged::Allocation::decode(self.code[self.at], &[]).is_some();
        if !allocates && !self.fields.kills_at(self.at) {
            self.call_unkilled = true;
        }
    }

    /// The call of `site`, which its row decoded (`closed::Stepped::Call`): a construction of a known class, the host's
    /// log edge, a closed function, or a dispatch over a method's union of targets.
    pub(in crate::aot::residual) fn called(
        &mut self,
        pc: usize,
        state: &[Val],
        instruction: WideInstruction,
        site: Invocation,
    ) -> Result<Held, String> {
        let (Callee::Register(callee), Arguments::Window { first, count }) =
            (site.callee, site.arguments)
        else {
            return Err(format!("a call of {:?}", site.callee));
        };
        let window = RegisterWindow { base: first, count };
        let receiver = match site.receiver {
            Receiver::Allocated => return self.construct(pc, state, callee, window),
            Receiver::Register(receiver) => receiver,
            receiver => return Err(format!("a call with receiver {receiver:?}")),
        };
        let call = Call {
            pc,
            state,
            instruction,
            site,
            callee,
            receiver,
            window,
        };
        let kind = kinds::register(state, callee)?;
        self.by_kind(call, kind)
    }

    /// The call `call` of its callee's kind `kind`: a function value, an array method, a Math function, builtin or
    /// Number method, a text method, or an intrinsic.
    fn by_kind(&mut self, call: Call<'_>, kind: Val) -> Result<Held, String> {
        match kind {
            Val::Closure(_) | Val::Bound(_) | Val::Closures(_, false) => {
                self.closure_call(call, kind)
            }
            Val::Invoke(_) | Val::Apply(_) | Val::Method(_) => self.method_call(call, kind),
            Val::Push(_) | Val::Pop(_) | Val::Join(_) => self.array_call(call, kind),
            Val::MathFunction(_) | Val::Builtin(_) | Val::NumberMethod(_) => {
                self.math_family_call(call, kind)
            }
            Val::CharCodeAt | Val::CharAt | Val::Substr => self.text_method_call(call, kind),
            _ => self.intrinsic_call(call, kind),
        }
    }

    /// A call of a closure: a closure, a bound closure, or a closure set (`closure_call`).
    fn closure_call(&mut self, call: Call<'_>, kind: Val) -> Result<Held, String> {
        match kind {
            Val::Closure(function) => {
                let function = self
                    .module
                    .analysis
                    .bodies
                    .callee(self.index, call.pc, function);
                self.call_method(call.state, function, None, call.receiver, call.window)
            }
            // A bound closure passes its maker's record, the closure's word.
            Val::Bound(function) => {
                let Held::Pointer(record) =
                    self.read(usize::from(call.callee), &Val::Bound(function))
                else {
                    return Err("a bound closure of no record".into());
                };
                let function = self
                    .module
                    .analysis
                    .bodies
                    .callee(self.index, call.pc, function);
                self.call_method(
                    call.state,
                    function,
                    Some(record),
                    call.receiver,
                    call.window,
                )
            }
            Val::Closures(functions, false) => {
                self.call_closures(call.state, call.instruction, &functions.get())
            }
            other => Err(format!("a call of {other:?}")),
        }
    }

    /// A call of a method: `f.call`, `f.apply`, or a method dispatched over its union of targets.
    fn method_call(&mut self, call: Call<'_>, kind: Val) -> Result<Held, String> {
        let window = call.window;
        match kind {
            // `f.call(receiver, ...)`: `f`'s call, its first argument `this` and the rest its arguments.
            Val::Invoke(function) if window.count > 0 => {
                let function = self
                    .module
                    .analysis
                    .bodies
                    .callee(self.index, call.pc, function);
                let arguments = RegisterWindow {
                    base: window.base + 1,
                    count: window.count - 1,
                };
                self.call_method(call.state, function, None, window.base, arguments)
            }
            // `f.apply(t, arguments)`: `f`'s call, `t` its `this` and the function's own arguments its arguments.
            Val::Apply(function) if call.site.forwards && window.count > 0 => {
                self.forwarded(call.pc, call.state, function, window)
            }
            Val::Method(atom) => self.dispatch(call.pc, call.state, call.instruction, atom),
            other => Err(format!("a call of {other:?}")),
        }
    }

    /// A call of an array method on the growing array in the receiver: `push`, `pop` or `join` (`ops::call`).
    fn array_call(&mut self, call: Call<'_>, kind: Val) -> Result<Held, String> {
        let Call {
            pc,
            state,
            site,
            receiver,
            window,
            ..
        } = call;
        match kind {
            Val::Push(values) => self.push(state, values, receiver, window),
            Val::Pop(array) => self.pop(pc, state, array, receiver, site.result),
            Val::Join(values) => self.join(state, values, receiver, window),
            other => Err(format!("a call of {other:?}")),
        }
    }

    /// A call of a `Math` function, a builtin, or a Number method.
    fn math_family_call(&mut self, call: Call<'_>, kind: Val) -> Result<Held, String> {
        let Call {
            pc,
            state,
            site,
            receiver,
            window,
            ..
        } = call;
        match kind {
            Val::MathFunction(native) => self.math_call(state, native, window),
            Val::Builtin(native) => match builtins::math_row(native) {
                Some(row) => self.math_row_call(state, row, window),
                None => self.builtin_call(pc, state, site.result, window),
            },
            Val::NumberMethod(index) => self.number_method(state, index, receiver, window),
            other => Err(format!("a call of {other:?}")),
        }
    }

    /// A call of a string or character method on the receiver: `charCodeAt`, `charAt` or `substr` (`ops::call`).
    fn text_method_call(&mut self, call: Call<'_>, kind: Val) -> Result<Held, String> {
        let Call {
            pc,
            state,
            site,
            receiver,
            window,
            ..
        } = call;
        match kind {
            // `charCodeAt` of a line at an index below its length: its unit (`stdin_lines`).
            Val::CharCodeAt
                if kinds::register(state, receiver)? == Val::Line && window.count > 0 =>
            {
                self.line_unit(state, receiver, window.base)
            }
            // `charCodeAt` of a Static text at a Static index: the code unit the analysis folded (`ops::call`).
            Val::CharCodeAt => match self.after(pc)?.get(usize::from(site.result)) {
                Some(Val::Int(unit)) if unit.min == unit.max => Ok(Held::Number(
                    code::constant(self.b, types::I32, i64::from(unit.min)),
                    RANK_INT32,
                )),
                kind => self.text_unit(state, receiver, window, kind),
            },
            // `charAt` of a Static text: the text the analysis folded, or a string value off the text's table.
            Val::CharAt => match self.after(pc)?.get(usize::from(site.result)) {
                Some(Val::Text(_)) => Ok(Held::Known),
                _ => self.text_char(state, receiver, window),
            },
            Val::Substr => self.bytes_suffix(state, receiver, window),
            other => Err(format!("a call of {other:?}")),
        }
    }

    /// A call of an intrinsic that answers whole: `String(value)`, an error constructor, the stdin line, an export,
    /// `console.log` (`Val::Log`) or its binding (`Val::LogBind`).
    fn intrinsic_call(&mut self, call: Call<'_>, kind: Val) -> Result<Held, String> {
        let Call {
            pc, state, window, ..
        } = call;
        match kind {
            // `String(value)`: the value captured as its text's one part (`ops::call`).
            Val::Constructor(kinds::Intrinsic::String) => {
                if window.count > 0 {
                    let argument = kinds::register(state, window.base)?;
                    let held = self.read(usize::from(window.base), &argument);
                    self.capture(pc as u32, 0, held, &argument);
                }
                Ok(Held::Known)
            }
            Val::Constructor(intrinsic) if heap::ERRORS.contains(&intrinsic) => {
                Ok(Held::Pointer(self.failure(pc, state, intrinsic, window)?))
            }
            // Standard input's next line; `createInterface`'s interface, a value the build holds whole (`stdin_lines`).
            Val::LineNext => self.next_line(),
            Val::Export(_) => Ok(Held::Known),
            Val::Log => self.log_call(state, window),
            // `console.log` bound to its console is `console.log` (`ops::call`), a whole value.
            Val::LogBind => Ok(Held::Known),
            other => Err(format!("a call of {other:?}")),
        }
    }

    /// `console.log(...)` (`Val::Log`): each argument printed after `Edge::LineSpace` where it is not first, the line
    /// ended by `Edge::LineEnd`.
    fn log_call(&mut self, state: &[Val], window: RegisterWindow) -> Result<Held, String> {
        for at in 0..window.count {
            if at > 0 {
                self.edge_call(Edge::LineSpace, &[]);
            }
            let slot = usize::from(window.base + at);
            let kind = kinds::register(state, window.base + at)?;
            print::print(self, print::Sink::Line, slot, &kind)?;
        }
        self.edge_call(Edge::LineEnd, &[]);
        Ok(Held::Known)
    }

    /// `f.apply(t, arguments)` (`ops::forwarding_call`): `f`'s call with `t`, the window's first register, as `this`
    /// and the function's own arguments, its saved parameters at its count.
    fn forwarded(
        &mut self,
        pc: usize,
        state: &[Val],
        function: u32,
        window: RegisterWindow,
    ) -> Result<Held, String> {
        let function = self.module.analysis.bodies.callee(self.index, pc, function);
        let Some(count) = self
            .kinds
            .forwarded_count(&self.module.analysis.bodies, function)
        else {
            return Err("a forwarding call of a function no single count reaches".into());
        };
        let this = self.receiver_word(state, window.base);
        self.call_passing(
            state,
            function,
            (None, this),
            call_emit::Passed::Forwarded(count),
        )
    }

    /// A call of `Number.prototype` method `index` (`ops::NUMBER_METHODS`) on the Number in `receiver`: its edge row
    /// writes the text into the arena and answers its bytes, their length in a frame slot.
    fn number_method(
        &mut self,
        state: &[Val],
        index: u8,
        receiver: u16,
        window: RegisterWindow,
    ) -> Result<Held, String> {
        let (_, edge, ..) = ops::NUMBER_METHODS
            .get(usize::from(index))
            .copied()
            .ok_or("a Number method past the table")?;
        let value = match self.read(usize::from(receiver), &kinds::register(state, receiver)?) {
            Held::Number(value, rank) => self.widen(value, rank, RANK_NUMBER),
            _ => return Err("a Number method of no Number".into()),
        };
        let digits = match self.read(
            usize::from(window.base),
            &kinds::register(state, window.base)?,
        ) {
            Held::Number(digits, RANK_INT32) if window.count > 0 => digits,
            _ => return Err("a Number method's digits that are no int32".into()),
        };
        let pointer = self.module.pointer;
        let length_at = self.length_slot();
        let bytes = self.edge_call(edge, &[value, digits, length_at])[0];
        let length = code::slot_word(self.b, pointer, length_at);
        Ok(Held::Bytes(bytes, length))
    }

    /// A call of a Math row (`builtins::math_row`): its Number operands (an Int's, widened), the row emitted by
    /// `closed_math::math_row` over the Emit stage, its result a Number, or an int32 for `Math.imul`, whose operands
    /// are their ToInt32 (an int32 as it is).
    fn math_row_call(
        &mut self,
        state: &[Val],
        call: quench_runtime::staged::call_native::MathCall,
        window: RegisterWindow,
    ) -> Result<Held, String> {
        let int32_operands = matches!(call, quench_runtime::staged::call_native::MathCall::Imul);
        let mut operands = Vec::with_capacity(usize::from(window.count));
        for at in 0..window.count {
            let register = window.base + at;
            let kind = kinds::register(state, register)?;
            match self.read(usize::from(register), &kind) {
                Held::Number(value, RANK_INT32) if int32_operands => operands.push(value),
                Held::Number(value, rank) => {
                    let number = self.widen(value, rank, RANK_NUMBER);
                    operands.push(match int32_operands {
                        true => quench_layers::engine::closed_math::int32_of_number(self.b, number),
                        false => number,
                    });
                }
                _ => return Err(format!("a Math row of {kind:?}")),
            }
        }
        let row = quench_layers::engine::closed_math::math_row(self.b, call, &operands);
        match row {
            Some((quench_runtime::staged::numeric::Domain::Float64, word)) => {
                Ok(Held::Number(word, RANK_NUMBER))
            }
            Some((quench_runtime::staged::numeric::Domain::Int32, word)) => {
                Ok(Held::Number(word, RANK_INT32))
            }
            _ => Err("a Math row the staged rows do not cover".into()),
        }
    }

    /// A call of a builtin (`builtins::call`): the folded int32 its result holds, or the argument's own Int, which
    /// the call answers unchanged (`parseInt` of an integer).
    fn builtin_call(
        &mut self,
        pc: usize,
        state: &[Val],
        result: impl Into<usize>,
        window: RegisterWindow,
    ) -> Result<Held, String> {
        match self.after(pc)?.get(result.into()) {
            Some(Val::Int(value)) if value.min == value.max => Ok(Held::Number(
                code::constant(self.b, types::I32, value.min),
                RANK_INT32,
            )),
            Some(Val::Int(_)) => {
                let argument = kinds::register(state, window.base)?;
                Ok(self.read(usize::from(window.base), &argument))
            }
            kind => Err(format!("a builtin's result of {kind:?}")),
        }
    }

    /// A call of `Math` function `native` (`ops::math_edge`): its edge row of the window's Numbers as binary64s,
    /// NaN for each it is not passed.
    fn math_call(
        &mut self,
        state: &[Val],
        native: Native,
        window: RegisterWindow,
    ) -> Result<Held, String> {
        let (edge, reads) = ops::math_edge(native).ok_or("a Math function with no edge row")?;
        let mut numbers = Vec::with_capacity(reads);
        for at in 0..reads as u16 {
            numbers.push(match at < window.count {
                true => {
                    let register = window.base + at;
                    let kind = kinds::register(state, register)?;
                    // An object's Number is its `valueOf`'s answer, called with it as `this` (`ops::to_number`).
                    let held = match kind.clone() {
                        Val::Object(class) => {
                            let function = ops::value_of(
                                self.module.program,
                                &self.module.analysis.facts,
                                class,
                            )
                            .ok_or("ToNumber of an object with no valueOf")?;
                            let none = RegisterWindow { base: 0, count: 0 };
                            self.call_method(state, function, None, register, none)?
                        }
                        kind => self.read(usize::from(register), &kind),
                    };
                    match held {
                        Held::Number(value, rank) => self.widen(value, rank, RANK_NUMBER),
                        _ => return Err(format!("a Math function of {kind:?}")),
                    }
                }
                false => code::number(self.b, f64::NAN),
            });
        }
        let result = self.edge_call(edge, &numbers)[0];
        Ok(Held::Number(result, RANK_NUMBER))
    }
}

/// A call as its row decoded it (`closed::Stepped::Call`): the instruction at `pc` in the state before it, its site, its
/// callee and receiver registers, and its argument window.
struct Call<'s> {
    pc: usize,
    state: &'s [Val],
    instruction: WideInstruction,
    site: Invocation,
    callee: u16,
    receiver: u16,
    window: RegisterWindow,
}
