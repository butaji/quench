//! Calls: the row's call site decoded to a callee, Math and builtin calls, and number methods.
use super::super::kinds::{RANK_INT32, RANK_NUMBER, Val};
use super::super::lower::Edge;
use super::super::{builtins, kinds, ops};
use super::{Emitter, Held};
use quench_layers::engine::closed_code::ir::types;
use quench_layers::engine::closed_code::{self as code, ir};
use quench_runtime::bytecode::{RegisterWindow, WideInstruction};
use quench_runtime::staged::{Arguments, Callee, Invocation, Receiver};
use quench_runtime::tier_surface::Native;

/// A decoded call site: its pc and instruction, its callee and receiver registers, its argument window, and the register
/// its result lands in.
#[derive(Clone, Copy)]
struct Call {
    pc: usize,
    instruction: WideInstruction,
    callee: u16,
    receiver: u16,
    window: RegisterWindow,
    result: u16,
    forwards: bool,
}

impl<'a, 'f> Emitter<'a, 'f> {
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
        let receiver = match site.receiver {
            Receiver::Allocated => return self.construct(pc, state, callee, window),
            Receiver::Register(receiver) => receiver,
            receiver => return Err(format!("a call with receiver {receiver:?}")),
        };
        let call = Call {
            pc,
            instruction,
            callee,
            receiver,
            window,
            result: site.result,
            forwards: site.forwards,
        };
        let kind = kinds::register(state, callee)?;
        self.called_kind(state, call, kind)
    }

    /// Dispatches a call by its callee's kind to the group that lowers it.
    fn called_kind(&mut self, state: &[Val], call: Call, kind: Val) -> Result<Held, String> {
        match kind {
            kind @ (Val::Closure(_) | Val::Bound(_) | Val::Closures(_, false)) => {
                self.called_closure(state, call, kind)
            }
            kind @ (Val::Invoke(_) | Val::Apply(_) | Val::Method(_)) => {
                self.called_method(state, call, kind)
            }
            kind @ (Val::Push(_) | Val::Pop(_) | Val::Join(_)) => {
                self.called_array(state, call, kind)
            }
            kind @ (Val::CharCodeAt
            | Val::CharAt
            | Val::Substr
            | Val::Substring(_)
            | Val::OwnString
            | Val::FromCharCode) => self.called_string(state, call, kind),
            kind => self.called_host(state, call, kind),
        }
    }

    /// The call of a closure: a closure, a bound closure (which passes its maker's record, the closure's word), or a set of
    /// closures that may not be absent.
    fn called_closure(&mut self, state: &[Val], call: Call, kind: Val) -> Result<Held, String> {
        match kind {
            Val::Closure(function) => {
                let function = self
                    .module
                    .analysis
                    .bodies
                    .callee(self.index, call.pc, function);
                self.call_method(state, function, None, call.receiver, call.window)
            }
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
                self.call_method(state, function, Some(record), call.receiver, call.window)
            }
            Val::Closures(functions, _) => {
                self.call_closures(state, call.instruction, &functions.get())
            }
            kind => Err(format!("a call of {kind:?}")),
        }
    }

    /// The call of a method: `f.call(receiver, ...)`, `f.apply(t, arguments)`, and a method's dispatch on its receiver.
    fn called_method(&mut self, state: &[Val], call: Call, kind: Val) -> Result<Held, String> {
        match kind {
            // `f.call(receiver, ...)`: `f`'s call, its first argument `this` and the rest its arguments.
            Val::Invoke(function) if call.window.count > 0 => {
                let function = self
                    .module
                    .analysis
                    .bodies
                    .callee(self.index, call.pc, function);
                let arguments = RegisterWindow {
                    base: call.window.base + 1,
                    count: call.window.count - 1,
                };
                self.call_method(state, function, None, call.window.base, arguments)
            }
            // `f.apply(t, arguments)`: `f`'s call, `t` its `this` and the function's own arguments its arguments.
            Val::Apply(function) if call.forwards && call.window.count > 0 => {
                self.forwarded(call.pc, state, function, call.window)
            }
            Val::Method(atom) => self.dispatch(call.pc, state, call.instruction, atom),
            kind => Err(format!("a call of {kind:?}")),
        }
    }

    /// The call of an array's `push`, `pop` or `join` (`ops::call`), on the growing array its receiver holds.
    fn called_array(&mut self, state: &[Val], call: Call, kind: Val) -> Result<Held, String> {
        match kind {
            Val::Push(site) => self.push_register(state, site, call.receiver, call.window.base),
            Val::Pop(array) => self.pop(call.pc, state, array, call.receiver, call.result),
            Val::Join(site) => self.join(state, site, call.receiver, call.window),
            kind => Err(format!("a call of {kind:?}")),
        }
    }

    /// The call of a string method (`ops::call`): `charCodeAt`, `charAt`, `substr`, `substring` and `toString` of a string
    /// value, and `String.fromCharCode`.
    fn called_string(&mut self, state: &[Val], call: Call, kind: Val) -> Result<Held, String> {
        let receiver = call.receiver;
        match kind {
            Val::CharCodeAt => self.called_char_code_at(state, call),
            Val::CharAt => self.called_char_at(state, call),
            Val::Substr => self.bytes_suffix(state, receiver, call.window),
            Val::Substring(_) => self.string_slice(state, receiver, call.window),
            Val::OwnString => Ok(self.read(usize::from(receiver), &Val::Str)),
            Val::FromCharCode => self.unit_string(state, call.window),
            kind => Err(format!("a call of {kind:?}")),
        }
    }

    /// `charCodeAt`: a line's unit below its length (`stdin_lines`), a string's unit, or the code unit a Static text at a
    /// Static index folds to (`ops::call`).
    fn called_char_code_at(&mut self, state: &[Val], call: Call) -> Result<Held, String> {
        let receiver = call.receiver;
        if kinds::register(state, receiver)? == Val::Line && call.window.count > 0 {
            return self.line_unit(state, receiver, call.window.base);
        }
        if kinds::register(state, receiver)? == Val::Str {
            return self.string_unit(state, receiver, call.window);
        }
        match self.after(call.pc)?.get(usize::from(call.result)) {
            Some(Val::Int(unit)) if unit.min == unit.max => Ok(Held::Number(
                code::constant(self.b, types::I32, unit.min),
                RANK_INT32,
            )),
            kind => self.text_unit(state, receiver, call.window, kind),
        }
    }

    /// `charAt`: a string value's character, else the text the analysis folded, or a string value off the text's table.
    fn called_char_at(&mut self, state: &[Val], call: Call) -> Result<Held, String> {
        let receiver = call.receiver;
        if kinds::register(state, receiver)? == Val::Str {
            return self.string_char(state, receiver, call.window);
        }
        match self.after(call.pc)?.get(usize::from(call.result)) {
            Some(Val::Text(_)) => Ok(Held::Known),
            _ => self.text_char(state, receiver, call.window),
        }
    }

    /// The call of a host function or constructor: `console.log`, `String(value)`, an error constructor, standard
    /// input's next line, and a host row; the rest are builtins (`called_native`).
    fn called_host(&mut self, state: &[Val], call: Call, kind: Val) -> Result<Held, String> {
        match kind {
            Val::Log => self.log_call(state, call.window),
            // `console.log` bound to its console is `console.log` (`ops::call`), a whole value; so is an export.
            Val::LogBind | Val::Export(_) => Ok(Held::Known),
            // `String(value)`: the value captured as its text's one part (`ops::call`).
            Val::Constructor(kinds::Intrinsic::String) => {
                self.string_of(call.pc, state, call.window)
            }
            Val::Constructor(intrinsic) if super::super::heap::ERRORS.contains(&intrinsic) => Ok(
                Held::Pointer(self.failure(call.pc, state, intrinsic, call.window)?),
            ),
            // Standard input's next line; `createInterface`'s interface, a value the build holds whole (`stdin_lines`).
            Val::LineNext => self.next_line(),
            Val::HostFunction(function) => self.called_lua(state, call, function),
            kind => self.called_native(state, call, kind),
        }
    }

    /// The call of Lua host function `function`: `print` writes its line and `error` raises; any other's call is its
    /// one argument's value, or a value the build holds (`builtins::host_call`), as `load`'s chunk is, a closure of no
    /// parent, which holds no word.
    fn called_lua(&mut self, state: &[Val], call: Call, function: u32) -> Result<Held, String> {
        match quench_runtime::HostFunctionId(function) {
            quench_lua::stdlib::PRINT_ID => self.log_call(state, call.window),
            quench_lua::stdlib::ERROR_ID => self.lua_error(call.pc, state, call.window),
            quench_lua::stdlib::LOAD_ID => Ok(Held::Known),
            _ if call.window.count == 0 => Ok(Held::Known),
            _ => {
                let kind = kinds::register(state, call.window.base)?;
                Ok(self.read(usize::from(call.window.base), &kind))
            }
        }
    }

    /// The call of a builtin: `Date`'s clock and time value, a `Math` function, a `Math` row or builtin, a Number method
    /// and a regexp method.
    fn called_native(&mut self, state: &[Val], call: Call, kind: Val) -> Result<Held, String> {
        match kind {
            // `Date.now()` reads the clock; a Date's `getTime` and `valueOf` its time value, which it holds whole.
            Val::Builtin(Native::DateNow) => Ok(self.time_value()),
            Val::Builtin(Native::DateGetTime | Native::DateValueOf) => {
                Ok(self.read(usize::from(call.receiver), &Val::Date))
            }
            Val::Builtin(native) => match builtins::math_row(native) {
                Some(row) => self.math_row_call(state, row, call.window),
                None => self.builtin_call(call.pc, state, call.result, call.window),
            },
            Val::MathFunction(native) => self.math_call(state, native, call.window),
            Val::NumberMethod(index) => {
                self.number_method(state, index, call.receiver, call.window)
            }
            Val::Matcher(method) => self.regexp_call(
                state,
                method,
                (call.pc, call.result),
                (call.receiver, call.window),
            ),
            kind => Err(format!("a call of {kind:?}")),
        }
    }

    /// `console.log(...)`: each argument printed as a piece of the line, a space between them, then the line's end.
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

    /// `String(value)`: its first argument captured as the one part of the text (`capture`); no argument is the empty text.
    fn string_of(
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

    /// A call of `Number.prototype` method `index` (`ops::NUMBER_METHODS`) on the Number in `receiver`: its edge row
    /// writes the text into the arena and answers its bytes, their length in a frame slot.
    pub(super) fn number_method(
        &mut self,
        state: &[Val],
        index: u8,
        receiver: u16,
        window: RegisterWindow,
    ) -> Result<Held, String> {
        let (_, edge, _, _, absent) = ops::NUMBER_METHODS[usize::from(index)];
        let value = match self.read(usize::from(receiver), &kinds::register(state, receiver)?) {
            Held::Number(value, rank) => self.widen(value, rank, RANK_NUMBER),
            _ => return Err("a Number method of no Number".into()),
        };
        let argument = match window.count {
            0 => Val::Undefined,
            _ => kinds::register(state, window.base)?,
        };
        let digits = match (&argument, absent) {
            (Val::Undefined, Some(absent)) => code::constant(self.b, ir::types::I32, absent),
            (argument, _) => match self.read(usize::from(window.base), argument) {
                Held::Number(digits, RANK_INT32) => digits,
                _ => return Err("a Number method's digits that are no int32".into()),
            },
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
    pub(super) fn math_row_call(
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
    pub(super) fn builtin_call(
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
    pub(super) fn math_call(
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
                    let held = match kind {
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
