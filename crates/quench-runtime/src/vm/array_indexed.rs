use super::array_view::{Match, Search};
use super::*;
use crate::staged::array_iteration::{self as step_rules, Answer, Effect, Kind};

mod callback_iteration;
mod element_access;
mod index_search;

/// The index a search answers when no element matches: `indexOf`, `lastIndexOf`, and a
/// `findIndex` or `findLastIndex` whose callback passes none.
pub(crate) const NOT_FOUND: f64 = -1.0;

/// What an array callback method's loop carries from one element to the next past its
/// setup (the receiver made an object, its length read once, the callback tested and the
/// result made): the state V8's `ArrayForEachLoopContinuation` resumes from. The native's own
/// loop runs it (`Vm::array_iteration_run`); a lane steps it one callback activation at a
/// time (`call_array_callback_miss`), and a frame of such a callback, once materialized,
/// finishes it on the general path (`CallCompletion::ArrayStep`).
#[derive(Clone, Copy)]
pub struct ArrayIteration {
    pub native: Native,
    pub receiver: Value,
    pub(super) callback: Value,
    pub(super) this_arg: Value,
    /// A map's or filter's result, a reducer's accumulator, `undefined` for the methods that
    /// make none and for a typed filter, which makes its result at the end.
    pub result: Value,
    /// Whether ArrayCreate made the result (`Vm::fresh_array_iteration`).
    pub(super) fresh: bool,
    pub(super) typed_array: bool,
    /// The elements visited, from the end for `findLast*` and `reduceRight`.
    pub visited: usize,
    pub length: usize,
    /// The elements a filter kept.
    pub(super) kept: usize,
}

impl ArrayIteration {
    pub(super) fn new(
        native: Native,
        receiver: Value,
        callback: Value,
        this_arg: Value,
        result: Value,
        fresh: bool,
        typed_array: bool,
        length: usize,
    ) -> Self {
        Self {
            native,
            receiver,
            callback,
            this_arg,
            result,
            fresh,
            typed_array,
            visited: 0,
            length,
            kept: 0,
        }
    }

    /// The index of the next element, which it counts as visited; `None` past the last
    /// (`staged::array_iteration::next_index`).
    pub fn advance(&mut self) -> Option<usize> {
        let (index, visited) =
            step_rules::next_index(Kind::of(self.native), self.visited, self.length)?;
        self.visited = visited;
        Some(index)
    }

    /// The method's value once every element was visited without a step ending it
    /// (`staged::array_iteration::completion`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn completion(&self) -> Value {
        match step_rules::completion(Kind::of(self.native), self.result) {
            Answer::Value(value) => value,
            Answer::NotFoundIndex => Value::number(NOT_FOUND),
        }
    }
}

impl Kind {
    /// The step kind of an array callback method: the one mapping from the runtime's natives
    /// to the staged step semantics, which the native loop and the lane both read. Only the
    /// eleven natives `Native::is_array_callback` names reach an iteration.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn of(native: Native) -> Self {
        match native {
            Native::ArrayForEach => Self::ForEach,
            Native::ArrayMap => Self::Map,
            Native::ArrayFilter => Self::Filter,
            Native::ArrayReduce => Self::Reduce,
            Native::ArrayReduceRight => Self::ReduceRight,
            _ => Self::of_search(native),
        }
    }

    /// The step kind of a search array callback method: `some`, `every` and the `find*` family.
    #[inline]
    fn of_search(native: Native) -> Self {
        match native {
            Native::ArraySome => Self::Some,
            Native::ArrayEvery => Self::Every,
            Native::ArrayFind => Self::Find,
            Native::ArrayFindIndex => Self::FindIndex,
            Native::ArrayFindLast => Self::FindLast,
            Native::ArrayFindLastIndex => Self::FindLastIndex,
            _ => unreachable!("an array iteration runs an array callback method"),
        }
    }
}

/// The values an `ArrayStepCall` roots: the receiver, callback, thisArg, result and element.
const ARRAY_STEP_VALUES: usize = 5;

impl ArrayIteration {
    /// The values the iteration reads once the callback passed `element` returns, which only
    /// it holds.
    pub(super) fn values(&self, element: Value) -> [Value; ARRAY_STEP_VALUES] {
        [
            self.receiver,
            self.callback,
            self.this_arg,
            self.result,
            element,
        ]
    }
}

/// A lane's array iteration whose callback's activation became a frame
/// (`CallCompletion::ArrayStep`): the loop's state, the element and index that callback was
/// passed, and roots for the values the iteration reads once its frame returns, which only
/// the iteration holds.
pub struct ArrayStepCall {
    iteration: ArrayIteration,
    element: Value,
    index: usize,
    roots: [crate::heap::RootId; ARRAY_STEP_VALUES],
}

impl Vm {
    /// The `ArrayStepCall` of a lane's iteration whose callback, passed `element` at `index`,
    /// becomes a frame.
    pub fn array_step_call(
        &mut self,
        iteration: ArrayIteration,
        element: Value,
        index: usize,
    ) -> ArrayStepCall {
        let roots = iteration.values(element).map(|value| self.heap.root(value));
        ArrayStepCall {
            iteration,
            element,
            index,
            roots,
        }
    }

    /// The value of the array callback method whose callback's frame (`ArrayStepCall`)
    /// returned `mapped`: its step, then the rest of its loop (`Vm::array_iteration_run`).
    pub(super) fn finish_array_step(
        &mut self,
        p: &ResidualProgram,
        call: ArrayStepCall,
        mapped: Value,
    ) -> Result<Value, JsError> {
        let ArrayStepCall {
            mut iteration,
            element,
            index,
            roots,
        } = call;
        let effect = self.iteration_effect(&mut iteration, index, element, mapped);
        let result = match self.apply_fresh_effect(&mut iteration, effect) {
            Some(value) => Ok(value),
            None => self.array_iteration_run(p, &mut iteration),
        };
        self.release_array_step(roots);
        result
    }

    /// Release what an `ArrayStepCall` rooted, as its frame unwinds.
    pub(super) fn abandon_array_step(&mut self, call: ArrayStepCall) {
        self.release_array_step(call.roots);
    }

    fn release_array_step(&mut self, roots: [crate::heap::RootId; ARRAY_STEP_VALUES]) {
        for root in roots {
            self.heap.release_root(root);
        }
    }
}
