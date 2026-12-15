//! The shape of a memory-copy import helper (`Vm::emscripten_memcpy_view_capture`): a
//! three-parameter function whose body is `view.copyWithin(a, b, b + n)` over one captured
//! binding, proved on its bytecode, so any spelling of the helper is recognized and no source
//! text or name decides it.

use crate::heap::EnvironmentRead;
use super::emscripten_memcpy::EMSCRIPTEN_MEMCPY_ARITY;
use crate::bytecode::OperandRef;
use super::*;
use crate::bytecode::{Atom, FieldBase, Operand, RETURN_REGISTER, Register};
use crate::staged::meaning_facts::{ValueStep, value_step};
use crate::staged::{Arguments, Callee, DecodeContext, Invocation, Operation, Receiver};

/// What a register or a frame local holds in a candidate helper body, as the walk proves it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum BodyValue {
    /// Parameter `index` of the function.
    Parameter(usize),
    /// The captured binding the body reads.
    View,
    /// The `copyWithin` method read from the view.
    Method,
    /// Parameter 1 plus parameter 2 (`src + num`).
    ParameterSum,
    /// The result of the body's one call.
    CallResult,
    /// Any other value.
    Other,
}

/// The parameter the body's `copyWithin` reads its source from, and the one its byte count comes from.
const SOURCE_PARAMETER: usize = 1;
const COUNT_PARAMETER: usize = 2;
const NO_FLAGS: Register = Register::from_raw(0);
/// The completion flag of a call whose result the body returns, as the flags register the call carries.
const RETURN_FLAGS: Register = Register::from_raw(RETURN_REGISTER);

/// The call's arguments, in order: `dest`, `src` and `src + num`.
const COPY_WITHIN_ARGUMENTS: [BodyValue; 3] = [
    BodyValue::Parameter(0),
    BodyValue::Parameter(1),
    BodyValue::ParameterSum,
];

/// The walk over a candidate body's operations (`copy_within_capture`). It accepts exactly one capture
/// load, one `copyWithin` read of the view, one addition of parameters 1 and 2, one call of the method on
/// the view with the arguments above, and a return of that call's result. Moves and loads of the
/// parameters may appear around them; nothing else may.
struct CopyWithinBody {
    /// The atom of `copyWithin` (`RuntimeAtoms::copy_within`).
    copy_within: Atom,
    /// The frame local each of the three parameters arrives in.
    locals: [usize; 3],
    /// What each register holds, `Other` past the end.
    registers: Vec<BodyValue>,
    /// The captured binding as its depth and slot, once its load is seen.
    capture: Option<(u16, u16)>,
    method_read: bool,
    summed: bool,
    /// The register the body's call writes.
    call: Option<Register>,
    /// Whether the body's completion is the call's (a return, or a call that returns).
    returned: bool,
}

impl CopyWithinBody {
    fn value(&self, register: Register) -> BodyValue {
        self.registers
            .get(register.index())
            .copied()
            .unwrap_or(BodyValue::Other)
    }

    fn define(&mut self, register: Register, value: BodyValue) {
        let index = register.index();
        if index >= self.registers.len() {
            self.registers.resize(index + 1, BodyValue::Other);
        }
        self.registers[index] = value;
    }

    fn local(&self, slot: u16) -> BodyValue {
        self.locals
            .iter()
            .position(|&local| local == usize::from(slot))
            .map_or(BodyValue::Other, BodyValue::Parameter)
    }

    fn operand(&self, operand: Operand) -> BodyValue {
        match operand.decode() {
            Some(OperandRef::Register(register)) => self.value(register),
            Some(OperandRef::Local(slot)) => self.local(slot),
            _ => BodyValue::Other,
        }
    }

    /// Walks one operation; `false` where the body holds any other operation.
    fn step(&mut self, operation: Operation<(), ()>, flags: Register) -> bool {
        let step = value_step(operation);
        if self.returned {
            return matches!(step, ValueStep::Nop);
        }
        match step {
            ValueStep::Call(call) => self.invoke(call, flags),
            ValueStep::Return(source) if flags == NO_FLAGS => self.ret(source),
            _ => flags == NO_FLAGS && self.data(step),
        }
    }

    /// The value steps of the body: parameter and capture loads, the view's method read, the sum.
    fn data(&mut self, step: ValueStep) -> bool {
        match step {
            ValueStep::Nop => true,
            ValueStep::Move {
                destination,
                source,
            } => {
                let value = self.value(source);
                self.define(destination, value);
                true
            }
            ValueStep::LoadLocal { destination, slot } => self.load_local(destination, slot),
            ValueStep::LoadCapture {
                destination,
                depth,
                slot,
            } => self.load_capture(destination, depth, slot),
            ValueStep::FieldRead {
                destination,
                atom,
                base,
            } => self.read_method(destination, atom, base),
            ValueStep::Add {
                destination,
                left,
                right,
            } => self.sum(destination, left, right),
            _ => false,
        }
    }

    fn load_local(&mut self, destination: Register, slot: u16) -> bool {
        match self.local(slot) {
            value @ BodyValue::Parameter(_) => {
                self.define(destination, value);
                true
            }
            _ => false,
        }
    }

    fn load_capture(&mut self, destination: Register, depth: u16, slot: u16) -> bool {
        if self.capture.is_some() {
            return false;
        }
        self.capture = Some((depth, slot));
        self.define(destination, BodyValue::View);
        true
    }

    fn read_method(&mut self, destination: Register, atom: Atom, base: FieldBase) -> bool {
        let on_view = base
            .register_index()
            .is_some_and(|register| self.value(register) == BodyValue::View);
        if self.method_read || !on_view || atom != self.copy_within {
            return false;
        }
        self.method_read = true;
        self.define(destination, BodyValue::Method);
        true
    }

    fn sum(&mut self, destination: Register, left: Operand, right: Operand) -> bool {
        let adds_parameters = self.operand(left) == BodyValue::Parameter(SOURCE_PARAMETER)
            && self.operand(right) == BodyValue::Parameter(COUNT_PARAMETER);
        if self.summed || !adds_parameters {
            return false;
        }
        self.summed = true;
        self.define(destination, BodyValue::ParameterSum);
        true
    }

    /// The body's one call: `view.copyWithin` on the view, with the arguments in order. Its flags are the
    /// completion flags only: a call that returns makes the body return.
    fn invoke(&mut self, call: Invocation, flags: Register) -> bool {
        let (
            Callee::Register(callee),
            Receiver::Register(receiver),
            Arguments::Window { first, count },
        ) = (call.callee, call.receiver, call.arguments)
        else {
            return false;
        };
        let on_method =
            self.value(callee) == BodyValue::Method && self.value(receiver) == BodyValue::View;
        let arguments = COPY_WITHIN_ARGUMENTS
            .iter()
            .enumerate()
            .all(|(index, expected)| {
                u16::try_from(index)
                    .ok()
                    .and_then(|offset| first.raw().checked_add(offset))
                    .map(Register::from_raw)
                    .is_some_and(|register| self.value(register) == *expected)
            });
        if self.call.is_some()
            || call.forwards
            || usize::from(count) != COPY_WITHIN_ARGUMENTS.len()
            || !on_method
            || !arguments
            || !(flags == NO_FLAGS || flags == RETURN_FLAGS)
        {
            return false;
        }
        self.call = Some(call.result);
        self.returned = flags != NO_FLAGS;
        self.define(call.result, BodyValue::CallResult);
        true
    }

    fn ret(&mut self, source: Register) -> bool {
        if self.call.is_none() || self.value(source) != BodyValue::CallResult {
            return false;
        }
        self.returned = true;
        true
    }
}

/// The captured binding `(depth, slot)` that the body of `function` reads as its view, when the body is
/// `(p0, p1, p2) => V.copyWithin(p0, p1, p1 + p2)` over that one capture. Parameters are proved by the
/// local each arrives in, or by the register it is promoted to; names play no part.
fn copy_within_capture(
    copy_within: Atom,
    function: &crate::bytecode::Function,
) -> Option<(u16, u16)> {
    let atoms: [Atom; 3] = function
        .parameter_atoms
        .get(..COPY_WITHIN_ARGUMENTS.len())?
        .try_into()
        .ok()?;
    let [first, second, third] = atoms.map(|atom| function.local_slot(atom));
    let locals = [first?, second?, third?];
    let mut body = CopyWithinBody {
        copy_within,
        locals,
        registers: Vec::new(),
        capture: None,
        method_read: false,
        summed: false,
        call: None,
        returned: false,
    };
    for (index, &local) in locals.iter().enumerate() {
        let promoted = u16::try_from(local)
            .ok()
            .and_then(|slot| function.promoted_register(slot));
        if let Some(register) = promoted {
            body.define(register, BodyValue::Parameter(index));
        }
    }
    step_copy_within_body(&mut body, function)?;
    body.capture.filter(|_| body.returned)
}

/// Runs each instruction of `function` through `body`; `None` at the first one the body does not admit.
fn step_copy_within_body(
    body: &mut CopyWithinBody,
    function: &crate::bytecode::Function,
) -> Option<()> {
    for instruction in function.instructions() {
        let (operation, flags) =
            Operation::<(), ()>::decode_completed(instruction, DecodeContext::EMPTY)?;
        if !body.step(operation, flags) {
            return None;
        }
    }
    Some(())
}

impl Vm {
    /// Recognizes the Emscripten memcpy import helper by its bytecode, whatever its spelling: a user
    /// function of exactly three parameters whose body is `(p0, p1, p2) => V.copyWithin(p0, p1, p1 + p2)`
    /// over one captured binding `V` (`copy_within_capture`). The binding is named by its capture's depth
    /// and slot in the owner's environment, never by name. The capture location is retained; the view itself
    /// is deliberately re-read on every call because Emscripten replaces it after `WebAssembly.Memory.grow()`.
    #[quench_macros::test_visible]
    pub(in crate::vm) fn emscripten_memcpy_view_capture(
        &self,
        function: Value,
        signature: &crate::WasmSignature,
    ) -> Option<(Value, usize)> {
        use crate::WasmType::I32;

        if signature.params.as_slice() != [I32, I32, I32] {
            return None;
        }
        let record = self.heap.function(function)?;
        let FunctionKind::User(program_id, function_id) = record.kind() else {
            return None;
        };
        let env = &record.env;
        let program = self.programs.get(program_id)?;
        let metadata = program.function_get(function_id as usize)?;
        if usize::from(metadata.params) != EMSCRIPTEN_MEMCPY_ARITY
            || metadata.inherited_with_scope
            || !metadata.binding_sites.is_empty()
        {
            return None;
        }
        let (depth, slot) = copy_within_capture(self.atom.runtime.copy_within, metadata)?;
        let owner_environment = self.environment_capture_env(*env, false, depth)?;
        let view_atom = self.captured_binding_atom(owner_environment, slot)?;
        self.lexical_capture_owner(*env, owner_environment, view_atom, slot)
    }

    /// Verifies that the statically resolved binding still names this slot in a plain lexical
    /// environment, walking from `environment` out to `owner_environment`, and gives the owner's
    /// capture location. Captured with/eval scopes can shadow a static outer declaration even though
    /// their parent chain also contains that slot.
    fn lexical_capture_owner(
        &self,
        environment: Value,
        owner_environment: Value,
        view_atom: Atom,
        slot: u16,
    ) -> Option<(Value, usize)> {
        let mut environment = environment;
        loop {
            let crate::heap::EnvironmentRecord {
                parent,
                function: owner_function,
                slots,
                scope,
            } = self.heap.environment(environment)?;
            if self.scope_shadows_capture(environment, self.heap.scope_view(*scope), view_atom)? {
                return None;
            }
            if environment == owner_environment {
                let owner_program_id = super::program_store::ProgramId::from_raw(
                    self.heap.scope_view(*scope).program()?,
                );
                let owner_program = self.programs.get(owner_program_id)?;
                if !self.owner_declares_atom(&owner_program, *owner_function, view_atom)?
                    || self.local_binding_slot(&owner_program, *owner_function, view_atom)?
                        != usize::from(slot)
                    || usize::from(slot) >= self.heap.environment_runs.len(*slots)
                {
                    return None;
                }
                return Some((environment, usize::from(slot)));
            }
            environment = *parent;
        }
    }

    /// Whether the scope `scope` of `environment` can shadow the binding `view_atom`: a root eval
    /// scope, a binding site, a with-object, or a binding of the atom itself.
    fn scope_shadows_capture(
        &self,
        environment: Value,
        scope: crate::heap::ScopeView<'_>,
        view_atom: Atom,
    ) -> Option<bool> {
        Some(
            scope.root_eval_scope()
                || scope.binding_site_pc().is_some()
                || !scope.with_objects().is_empty()
                || self
                    .heap
                    .environment_bindings(environment)?
                    .iter()
                    .any(|(atom, _)| *atom == view_atom),
        )
    }

    /// Whether function `owner_function` of `owner_program` declares `view_atom` as its own: a
    /// root's global declaration, else one of its environment atoms.
    fn owner_declares_atom(
        &self,
        owner_program: &ResidualProgram,
        owner_function: u32,
        view_atom: Atom,
    ) -> Option<bool> {
        let owner_metadata = owner_program.function_get(owner_function as usize)?;
        Some(if owner_function == super::ROOT_FUNCTION_ID {
            owner_metadata.declares_global_lexical(view_atom)
                || (owner_program.root_variables_are_local()
                    && owner_metadata.global_var_atoms().contains(&view_atom))
        } else {
            owner_metadata.declares_environment_atom(view_atom)
        })
    }

    /// The atom of the binding in local `slot` of the function that owns `environment`: the name a
    /// capture of that slot reads, which the environment walk then verifies.
    fn captured_binding_atom(&self, environment: Value, slot: u16) -> Option<Atom> {
        let crate::heap::EnvironmentRecord {
            function, scope, ..
        } = self.heap.environment(environment)?;
        let program = self
            .programs
            .get(super::program_store::ProgramId::from_raw(
                self.heap.scope_view(*scope).program()?,
            ))?;
        program
            .function_get(*function as usize)?
            .local_atoms
            .get(usize::from(slot))
            .copied()
    }
}
