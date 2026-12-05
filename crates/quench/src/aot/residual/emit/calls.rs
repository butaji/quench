//! The calls a residual instruction makes (`called`): a function value's call, a library method
//! on a growing array or text, a builtin or Math function, and the writes of the host's log.
use super::*;

/// A call instruction as its row decoded it: its pc, the invocation, the callee's register, the receiver's register
/// and the argument window.
#[derive(Clone, Copy)]
struct Call {
    pc: usize,
    site: Invocation,
    callee: u16,
    receiver: u16,
    window: RegisterWindow,
}

impl Emitter<'_, '_> {
    /// The call of `site`, which its row decoded (`closed::Stepped::Call`): a construction of a known
    /// class, the host's log edge, a closed function, or a dispatch over a method's union of targets.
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
        let Receiver::Register(receiver) = site.receiver else {
            return self.unregistered_receiver(pc, state, callee, window, site.receiver);
        };
        let call = Call {
            pc,
            site,
            callee,
            receiver,
            window,
        };
        match kinds::register(state, callee)? {
            Val::Log => self.log_call(state, window),
            Val::Closure(function) => self.closure_call(state, call, function),
            Val::Bound(function) => self.bound_call(state, call, function),
            Val::Closures(functions, false) => self.call_closures(state, instruction, &functions),
            Val::Invoke(function) if window.count > 0 => self.invoke_call(state, call, function),
            Val::Apply(function) if site.forwards && window.count > 0 => {
                self.forwarded(pc, state, function, window)
            }
            Val::Method(atom) => self.dispatch(pc, state, instruction, atom),
            kind => self.library_call(state, call, kind),
        }
    }

    /// A call whose receiver is no register: a construction of a class, or a receiver the row does not decode.
    fn unregistered_receiver(
        &mut self,
        pc: usize,
        state: &[Val],
        callee: u16,
        window: RegisterWindow,
        receiver: Receiver,
    ) -> Result<Held, String> {
        match receiver {
            Receiver::Allocated => self.construct(pc, state, callee, window),
            receiver => Err(format!("a call with receiver {receiver:?}")),
        }
    }

    /// The host's `console.log`: each argument printed as its kind (`print::print`), a line space between them.
    fn log_call(&mut self, state: &[Val], window: RegisterWindow) -> Result<Held, String> {
        for at in 0..window.count {
            if at > 0 {
                self.edge_call(Edge::LineSpace, &[]);
            }
            let slot = usize::from(window.base + at);
            let kind = kinds::register(state, window.base + at)?;
            super::super::print::print(self, super::super::print::Sink::Line, slot, &kind)?;
        }
        self.edge_call(Edge::LineEnd, &[]);
        Ok(Held::Known)
    }

    /// A call of a closed function: its callee is the function the analysis resolved at this pc.
    fn closure_call(&mut self, state: &[Val], call: Call, function: u32) -> Result<Held, String> {
        let function = self
            .module
            .analysis
            .bodies
            .callee(self.index, call.pc, function);
        self.call_method(state, function, None, call.receiver, call.window)
    }

    /// A call of a bound closure: it passes its maker's record, the closure's word.
    fn bound_call(&mut self, state: &[Val], call: Call, function: u32) -> Result<Held, String> {
        let Held::Pointer(record) = self.read(usize::from(call.callee), &Val::Bound(function))
        else {
            return Err("a bound closure of no record".into());
        };
        self.call_method(state, function, Some(record), call.receiver, call.window)
    }

    /// `f.call(receiver, ...)`: `f`'s call, its first argument `this` and the rest its arguments.
    fn invoke_call(&mut self, state: &[Val], call: Call, function: u32) -> Result<Held, String> {
        let function = self
            .module
            .analysis
            .bodies
            .callee(self.index, call.pc, function);
        let window = call.window;
        let arguments = RegisterWindow {
            base: window.base + 1,
            count: window.count - 1,
        };
        self.call_method(state, function, None, window.base, arguments)
    }

    /// The calls of a growing array's and a text's methods, and of the stdin lines.
    fn library_call(&mut self, state: &[Val], call: Call, kind: Val) -> Result<Held, String> {
        let window = call.window;
        let receiver = call.receiver;
        match kind {
            Val::Push(site) => self.push(state, site, receiver, window),
            Val::Pop(array) => self.pop(call.pc, state, array, receiver, call.site.result),
            Val::Join(site) => self.join(state, site, receiver, window),
            // `charCodeAt` of a line at an index below its length: its unit (`stdin_lines`).
            Val::CharCodeAt
                if kinds::register(state, receiver)? == Val::Line && window.count > 0 =>
            {
                self.line_unit(state, receiver, window.base)
            }
            // `charCodeAt` of a Static text at a Static index: the code unit the analysis folded (`ops::call`).
            Val::CharCodeAt => self.folded_char_code(call.pc, call.site.result),
            // Standard input's next line; `createInterface`'s interface, a value the build holds whole (`stdin_lines`).
            Val::LineNext => self.next_line(),
            kind => self.host_call(state, call, kind),
        }
    }

    /// The calls of the host's builtins: Math functions and rows, `Number.prototype` methods, the `String` and error
    /// constructors, and the module's exports, each a value the build holds whole or an edge row.
    fn host_call(&mut self, state: &[Val], call: Call, kind: Val) -> Result<Held, String> {
        let window = call.window;
        match kind {
            Val::MathFunction(native) => self.math_call(state, native, window),
            Val::Builtin(native) => match builtins::math_row(native) {
                Some(row) => self.math_row_call(state, row, window),
                None => self.builtin_call(call.pc, state, call.site.result, window),
            },
            Val::NumberMethod(index) => self.number_method(state, index, call.receiver, window),
            Val::Constructor(kinds::Intrinsic::String) => {
                self.string_constructor(call.pc, state, window)
            }
            Val::Constructor(intrinsic) if super::super::heap::ERRORS.contains(&intrinsic) => Ok(
                Held::Pointer(self.failure(call.pc, state, intrinsic, window)?),
            ),
            Val::Export(_) => Ok(Held::Known),
            callee => Err(format!("a call of {callee:?}")),
        }
    }

    /// `charCodeAt` of a Static text: the code unit the result's kind holds as one int, folded to a constant.
    fn folded_char_code(&mut self, pc: usize, result: u16) -> Result<Held, String> {
        match self.after(pc)?.get(usize::from(result)) {
            Some(Val::Int(unit)) if unit.min == unit.max => Ok(Held::Number(
                code::constant(self.b, types::I32, i64::from(unit.min)),
                RANK_INT32,
            )),
            kind => Err(format!("a charCodeAt of {kind:?}")),
        }
    }

    /// `String(value)`: the value captured as its text's one part (`ops::call`).
    fn string_constructor(
        &mut self,
        pc: usize,
        state: &[Val],
        window: RegisterWindow,
    ) -> Result<Held, String> {
        if window.count > 0 {
            let kind = kinds::register(state, window.base)?;
            let held = self.read(usize::from(window.base), &kind);
            self.capture(pc as u32, 0, held, &kind);
        }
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
        let Argc::Count(count) = self.kinds.argc else {
            return Err("a forwarding call of a function no single count reaches".into());
        };
        let this = self.receiver_word(state, window.base);
        self.call_passing(
            state,
            function,
            (None, this),
            super::super::call_emit::Passed::Forwarded(count),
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
        let (_, edge, _) = ops::NUMBER_METHODS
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
                true => self.math_argument(state, window.base + at)?,
                false => code::number(self.b, f64::NAN),
            });
        }
        let result = self.edge_call(edge, &numbers)[0];
        Ok(Held::Number(result, RANK_NUMBER))
    }

    /// One Math argument of the register `register` as a binary64: an object's Number is its `valueOf`'s answer, called
    /// with it as `this` (`ops::to_number`).
    fn math_argument(&mut self, state: &[Val], register: u16) -> Result<ir::Value, String> {
        let kind = kinds::register(state, register)?;
        let held = match kind.clone() {
            Val::Object(class) => {
                let function =
                    ops::value_of(self.module.program, &self.module.analysis.facts, class)
                        .ok_or("ToNumber of an object with no valueOf")?;
                let none = RegisterWindow { base: 0, count: 0 };
                self.call_method(state, function, None, register, none)?
            }
            kind => self.read(usize::from(register), &kind),
        };
        match held {
            Held::Number(value, rank) => Ok(self.widen(value, rank, RANK_NUMBER)),
            _ => Err(format!("a Math function of {kind:?}")),
        }
    }

    /// Notes a call the emitter makes at the instruction being emitted: the field table must kill at it.
    pub(in crate::aot::residual) fn note_call(&mut self) {
        // An allocation (a closure, an array, an object literal) runs no guest code and writes only what it makes.
        let allocates =
            quench_runtime::staged::Allocation::decode(self.code[self.at], &[]).is_some();
        if !allocates && !self.fields.kills_at(self.at) {
            self.call_unkilled = true;
        }
    }
}
