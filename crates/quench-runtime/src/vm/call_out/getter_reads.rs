//! The interpreter's primitives of a read that met a getter, run by the staged getter row
//! (`staged::call_getter::step_getter_call_of`) that the lane runs too: a native getter's pure
//! value, a script getter pushed as the frame's next in-loop activation, else the read's own
//! [[Get]], which calls the getter.

use super::*;
use crate::staged::Arenas;
use crate::staged::Concrete;
use crate::staged::call_getter::{GetterAnswer, GetterCall, GetterKind, step_getter_call_of};

/// The [[Get]] a read that met a getter makes where the row neither answers nor pushes it.
#[derive(Clone, Copy)]
pub(super) enum GetterRead {
    Named { atom: Atom, cache_site: u16 },
    Keyed(Value),
}

/// A getter met by the read of frame `frame` at resume PC `pc` that writes `destination`.
struct InterpreterGetter<'a> {
    vm: &'a mut Vm,
    p: &'a ResidualProgram,
    frame: usize,
    pc: usize,
    destination: Register,
    read: GetterRead,
}

impl InterpreterGetter<'_> {
    /// The read's own [[Get]] of `base`.
    fn get(&mut self, base: Value) -> Result<Loaded, JsError> {
        match self.read {
            GetterRead::Named { atom, cache_site } => {
                self.vm.named_field_value(self.p, base, atom, cache_site)
            }
            GetterRead::Keyed(key) => self.vm.get_index(self.p, base, key),
        }
        .map(Loaded::Value)
    }
}

impl GetterAnswer<Concrete<Arenas>> for InterpreterGetter<'_> {
    type Target = (ProgramId, u32, Value);
    type Value = Value;

    fn kind(&mut self, _: &mut Concrete<Arenas>, getter: Value) -> GetterKind {
        match self.vm.function_record(getter) {
            Some(record) if matches!(record.kind(), FunctionKind::Native(_)) => GetterKind::Native,
            _ => GetterKind::Script,
        }
    }

    fn target(&mut self, _: &mut Concrete<Arenas>, getter: Value) -> Option<Self::Target> {
        self.vm.in_loop_call_target(self.p, getter)
    }

    fn pure_native(&mut self, _: &mut Concrete<Arenas>, getter: Value, base: Value) -> Option<Value> {
        self.vm.pure_native_getter_value(getter, base)
    }

    /// The interpreter runs no frameless body, so only the call answers a script getter.
    fn read_answer(&mut self, _: &mut Concrete<Arenas>, _: &Self::Target, _: Value) -> Option<Value> {
        None
    }

    fn memoize(&mut self, _: &mut Concrete<Arenas>, _: &Self::Target, _: Value, _: Value) {}
}

impl GetterCall<Concrete<Arenas>> for InterpreterGetter<'_> {
    type Answer = Self;
    type Out = Result<Loaded, JsError>;

    fn answers(&mut self) -> &mut Self {
        self
    }

    fn answer(&mut self, _: &mut Concrete<Arenas>, value: Value) -> Self::Out {
        Ok(Loaded::Value(value))
    }

    fn call_native(&mut self, _: &mut Concrete<Arenas>, _: Value, base: Value) -> Self::Out {
        self.get(base)
    }

    /// A script getter the loop may push runs as the frame's next activation, writing the read's
    /// register on its return; any other getter is called by the read's [[Get]].
    fn call(
        &mut self,
        _: &mut Concrete<Arenas>,
        getter: Value,
        base: Value,
        target: Option<(ProgramId, u32, Value)>,
    ) -> Self::Out {
        if let Some(target) = target.filter(|_| !self.vm.push_blocked(self.p, self.frame))
            && let Some(pushed) = self.vm.push_in_loop_call(
                self.p,
                self.frame,
                self.pc,
                target,
                getter,
                base,
                &[],
                self.destination,
            )
        {
            return pushed.map(Loaded::Pushed);
        }
        self.get(base)
    }
}

impl Vm {
    /// The read `read` of `base` by frame `frame` at resume PC `pc`, writing `destination`, that met
    /// `getter`: the staged getter row over the interpreter's primitives.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn getter_read(
        &mut self,
        p: &ResidualProgram,
        (frame, pc): (usize, usize),
        getter: Value,
        base: Value,
        destination: Register,
        read: GetterRead,
    ) -> Result<Loaded, JsError> {
        let mut stage = self.heap_reads().reading_stage();
        let mut call = InterpreterGetter {
            vm: self,
            p,
            frame,
            pc,
            destination,
            read,
        };
        step_getter_call_of(
            &mut stage,
            &mut call,
            getter,
            base,
            true,
        )
    }
}
