//! Destructuring compilation: binding iterators.

use super::*;
use crate::bytecode::Emit as _;

impl FunctionCompiler<'_, '_> {
    pub(super) fn binding_iterator(&mut self, source: Register) -> BindingIterator {
        let iterator = self.reg();
        self.emit(Op::GetIterator, iterator, source, Register::from_raw(0), 0);
        let next = self.reg();
        let next_atom = self.owner.atom("next");
        let cache = self.owner.cache_site();
        self.emit(
            Op::GetField,
            next,
            Register::from_raw(FieldBase::register(iterator).0),
            Register::from_raw(cache),
            next_atom.raw(),
        );
        let done = self.literal(Constant::Boolean(false));
        BindingIterator {
            iterator,
            next,
            done,
        }
    }

    pub(super) fn binding_iterator_step(&mut self, iterator: BindingIterator) -> Register {
        let value = self.reg();
        let undefined = self.literal(Constant::Undefined);
        self.emit(Op::Move, value, undefined, Register::from_raw(0), 0);
        let call_next = self.emit(
            Op::JumpFalse,
            iterator.done,
            Register::from_raw(0),
            Register::from_raw(0),
            0,
        );
        let already_done = self.emit(
            Op::Jump,
            Register::from_raw(0),
            Register::from_raw(0),
            Register::from_raw(0),
            0,
        );
        self.patch(call_next);

        let next_start = self.code.len() as u32;
        let next_end = self.call_iterator_next(iterator, value);
        let after_next_error = self.emit(
            Op::Jump,
            Register::from_raw(0),
            Register::from_raw(0),
            Register::from_raw(0),
            0,
        );
        self.next_error_handler(iterator, next_start, next_end);
        self.patch(after_next_error);
        self.patch(already_done);
        value
    }

    /// The handler of a throw from the iterator's `next` over `start..end`: it marks the iterator
    /// done and rethrows the error.
    fn next_error_handler(&mut self, iterator: BindingIterator, start: u32, end: u32) {
        let target = self.code.len() as u32;
        let error_atom = self.hidden_local("\0quench:iterator-next-error");
        self.push_local_handler(start, end, target, error_atom);
        let original_error = self.load_atom(error_atom);
        let done = self.literal(Constant::Boolean(true));
        self.emit(Op::Move, iterator.done, done, Register::from_raw(0), 0);
        self.emit(
            Op::Throw,
            original_error,
            Register::from_raw(0),
            Register::from_raw(0),
            0,
        );
    }

    /// Calls the iterator's `next`, records the step's `done` flag and, unless the step is done,
    /// reads the result's `value` into `value`. Returns the code offset past the step.
    fn call_iterator_next(&mut self, iterator: BindingIterator, value: Register) -> u32 {
        let result = self.reg();
        self.emit(Op::Call, result, iterator.next, iterator.iterator, 0);
        self.emit(
            Op::RequireIteratorResult,
            Register::from_raw(0),
            result,
            Register::from_raw(0),
            0,
        );
        let done_value = self.reg();
        self.get_result_field(result, "done", done_value);
        self.emit(
            Op::Move,
            iterator.done,
            done_value,
            Register::from_raw(0),
            0,
        );
        let read_value = self.emit(
            Op::JumpFalse,
            done_value,
            Register::from_raw(0),
            Register::from_raw(0),
            0,
        );
        let end_step = self.emit(
            Op::Jump,
            Register::from_raw(0),
            Register::from_raw(0),
            Register::from_raw(0),
            0,
        );
        self.patch(read_value);
        self.get_result_field(result, "value", value);
        self.patch(end_step);
        self.code.len() as u32
    }

    /// Reads the field `name` of the iterator result in `result` into `dst`.
    fn get_result_field(&mut self, result: Register, name: &str, dst: Register) {
        let atom = self.owner.atom(name);
        let cache = self.owner.cache_site();
        self.emit(
            Op::GetField,
            dst,
            Register::from_raw(FieldBase::register(result).0),
            Register::from_raw(cache),
            atom.raw(),
        );
    }

    pub(super) fn binding_iterator_rest(&mut self, iterator: BindingIterator) -> Register {
        let rest = self.make_empty_array();
        let index = self.literal(Constant::Number(0.0));
        let head = self.code.len() as u32;
        let value = self.binding_iterator_step(iterator);
        let append = self.emit(
            Op::JumpFalse,
            iterator.done,
            Register::from_raw(0),
            Register::from_raw(0),
            0,
        );
        let end = self.emit(
            Op::Jump,
            Register::from_raw(0),
            Register::from_raw(0),
            Register::from_raw(0),
            0,
        );
        self.patch(append);
        self.emit_set_index(value, rest, index, false);
        let next_index = self.reg();
        self.emit(Op::IncDec, next_index, index, Register::from_raw(0), 0);
        self.emit(Op::Move, index, next_index, Register::from_raw(0), 0);
        self.emit(
            Op::Jump,
            Register::from_raw(0),
            Register::from_raw(0),
            Register::from_raw(0),
            head,
        );
        self.patch(end);
        rest
    }

    /// A fresh array with no elements, in a new register.
    fn make_empty_array(&mut self) -> Register {
        let array = self.reg();
        self.emit(
            Op::MakeArray,
            array,
            Register::from_raw(0),
            Register::from_raw(0),
            0,
        );
        array
    }

    pub(super) fn binding_iterator_close(&mut self, iterator: BindingIterator) {
        let close = self.emit(
            Op::JumpFalse,
            iterator.done,
            Register::from_raw(0),
            Register::from_raw(0),
            0,
        );
        let end = self.emit(
            Op::Jump,
            Register::from_raw(0),
            Register::from_raw(0),
            Register::from_raw(0),
            0,
        );
        self.patch(close);
        self.close_iterator(iterator.iterator);
        self.patch(end);
    }

    pub(super) fn begin_binding_iterator_protection(
        &mut self,
        iterator: BindingIterator,
    ) -> (u32, Atom) {
        let iterator_atom = self.hidden_local("\0quench:binding-iterator");
        self.store_atom(iterator_atom, iterator.iterator);
        self.emit(
            Op::IteratorCleanupPush,
            iterator.iterator,
            iterator.done,
            Register::from_raw(0),
            0,
        );
        self.iterations.closures.push(IteratorClosure {
            iterator: iterator_atom,
            asynchronous: false,
            control_depth: self.controls.len(),
        });
        let error_atom = self.hidden_local("\0quench:binding-iterator-error");
        (self.code.len() as u32, error_atom)
    }

    /// A generator resumed with `return` while suspended inside the pattern
    /// closes the pattern's iterator first, then returns through the enclosing
    /// loop and finally owners, as an explicit return statement would.
    pub(super) fn binding_iterator_return_path(
        &mut self,
        iterator: BindingIterator,
    ) -> (Option<u32>, Option<u16>) {
        if !self.kind.is_generator() {
            return (None, None);
        }
        let return_atom = self.hidden_local("\0quench:binding-iterator-return");
        let return_target = self.code.len() as u32;
        self.emit(
            Op::IteratorCleanupPop,
            Register::from_raw(0),
            Register::from_raw(0),
            Register::from_raw(0),
            0,
        );
        self.binding_iterator_close(iterator);
        let closure = self
            .iterations
            .closures
            .pop()
            .expect("pattern cleanup owner");
        let value = self.load_atom(return_atom);
        self.emit_return(value);
        self.iterations.closures.push(closure);
        (Some(return_target), self.local_slot(return_atom))
    }

    /// Pushes a handler over `start..end` that enters `target` with the thrown value in the
    /// local `error_atom`, with no return path.
    fn push_local_handler(&mut self, start: u32, end: u32, target: u32, error_atom: Atom) {
        self.records.handlers.push(crate::bytecode::Handler {
            start,
            end,
            target,
            slot: self
                .local_slot(error_atom)
                .map(crate::bytecode::ThrownValueSlot::Local),
            return_target: None,
            return_slot: None,
            with_depth: self.with_depth,
        });
    }

    /// Pushes the handler of a pattern's abrupt completions over `range`: it enters `target` with
    /// the thrown value in `error_atom`, and returns through `return_path` when a generator is
    /// resumed with `return`.
    fn push_abrupt_handler(
        &mut self,
        (start, end): (u32, u32),
        target: u32,
        error_atom: Atom,
        (return_target, return_slot): (Option<u32>, Option<u16>),
    ) {
        self.records.handlers.push(crate::bytecode::Handler {
            start,
            end,
            target,
            slot: self
                .local_slot(error_atom)
                .map(crate::bytecode::ThrownValueSlot::Local),
            return_target,
            return_slot,
            with_depth: self.with_depth,
        });
    }

    pub(super) fn end_binding_iterator_protection(
        &mut self,
        iterator: BindingIterator,
        start: u32,
        error_atom: Atom,
    ) {
        let end = self.code.len() as u32;
        let normal_exit = self.forward_jump();
        let (return_target, return_slot) = self.binding_iterator_return_path(iterator);
        let abrupt_target = self.code.len() as u32;
        self.push_abrupt_handler(
            (start, end),
            abrupt_target,
            error_atom,
            (return_target, return_slot),
        );
        self.close_iterator_then_rethrow(iterator, error_atom);
        self.patch_instruction(normal_exit, self.code.len() as u32);
        self.binding_iterator_close(iterator);
        self.emit(
            Op::IteratorCleanupPop,
            Register::from_raw(0),
            Register::from_raw(0),
            Register::from_raw(0),
            0,
        );
        self.iterations.closures.pop();
    }

    /// The abrupt path's close: closes the iterator unless it is done, then rethrows the error held
    /// in `error_atom`. An error from the close itself is ignored, so the original error is rethrown.
    fn close_iterator_then_rethrow(&mut self, iterator: BindingIterator, error_atom: Atom) {
        let close = self.emit(
            Op::JumpFalse,
            iterator.done,
            Register::from_raw(0),
            Register::from_raw(0),
            0,
        );
        let close_exit = self.forward_jump();
        self.patch(close);
        let close_start = self.code.len() as u32;
        self.close_iterator(iterator.iterator);
        let close_end = self.code.len() as u32;
        let close_normal = self.forward_jump();
        let ignored_atom = self.hidden_local("\0quench:binding-iterator-close-error");
        let ignored_target = self.code.len() as u32;
        self.push_local_handler(close_start, close_end, ignored_target, ignored_atom);
        let rethrow_target = self.code.len() as u32;
        let original_error = self.load_atom(error_atom);
        self.emit(
            Op::IteratorCleanupPop,
            Register::from_raw(0),
            Register::from_raw(0),
            Register::from_raw(0),
            0,
        );
        self.emit(
            Op::Throw,
            original_error,
            Register::from_raw(0),
            Register::from_raw(0),
            0,
        );
        self.patch_instruction(close_exit, rethrow_target);
        self.patch_instruction(close_normal, rethrow_target);
    }

    pub(super) fn emit_copy_data_properties(
        &mut self,
        source: Register,
        excluded: &[Register],
    ) -> Register {
        let target = self.reg();
        self.emit(
            Op::MakeObject,
            target,
            Register::from_raw(0),
            Register::from_raw(0),
            0,
        );
        let exclusions = self.reg();
        self.emit(
            Op::MakeArray,
            exclusions,
            Register::from_raw(0),
            Register::from_raw(0),
            0,
        );
        for (position, excluded_key) in excluded.iter().copied().enumerate() {
            let index = self.literal(Constant::Number(position as f64));
            self.emit_set_index(excluded_key, exclusions, index, false);
        }
        self.emit(Op::CopyDataProperties, target, source, exclusions, 0);
        target
    }
}
