//! The direct runs of the packed step helper (`vm_steps::body_step_packed_in_lane`). The helper decodes the
//! instruction's staged operation (`Operation::direct_helper`) and runs its direct arm, which reads the running
//! frame and declines, before any effect, where the general step decides. A declined row runs the general step
//! (`lane_body_step`) from its PC; a completed one skips the frame bookkeeping and base refreshes, which only
//! guest code or an allocation need. The arm is the one `Vm::step` runs (`write_binary_result`), so both paths
//! share their semantics. The planner admits a row only where its site's feedback makes a decline rare
//! (`function::feedback_admits`).

use super::operand_feedback::{OperandClass, OperandKinds};
use super::*;
use crate::compiled::LANE_CALL_COMPLETED;
#[allow(unused_imports)]
use crate::ext_traits::*;
use quench_runtime::bytecode::{Atom, FieldBase, Operand};
use quench_runtime::staged::meaning_fast::{self as direct_run, DirectArms, DirectFeedback};
use quench_runtime::staged::{DecodeContext, Operation};
use quench_runtime::vm::field_cache::FieldCacheProbe;

/// The staged operation the packed helper runs directly, decoded from `instruction`, where it has a direct arm.
pub(crate) fn direct_operation(instruction: WideInstruction) -> Option<Operation<(), ()>> {
    Operation::decode(instruction, DecodeContext::EMPTY)
        .filter(|operation| operation.direct_helper())
}

/// Whether the packed helper runs `instruction` directly, so the planner packs its step (`steps::packed_words`).
pub(crate) fn covers(instruction: WideInstruction) -> bool {
    direct_operation(instruction).is_some()
}

/// Whether the site's feedback admits the direct run of the packed instruction `words` (`Step::Helper` rows
/// carry them), as the staged feedback of its operation asks (`meaning_fast::direct_feedback`). Other rows
/// decline the direct run.
pub(crate) fn admits(
    words: [u64; 2],
    site: Option<OperandKinds>,
    fields: Option<&dyn Fn(u16) -> bool>,
) -> bool {
    let Ok(imm) = u32::try_from(words[1]) else {
        return false;
    };
    let Some(instruction) = WideInstruction::from_words(words[0], imm) else {
        return false;
    };
    let Some(operation) = direct_operation(instruction) else {
        return false;
    };
    match direct_run::direct_feedback(&operation, instruction) {
        Some(DirectFeedback::Unconditional) => true,
        Some(DirectFeedback::OperandKinds) => {
            site.is_some_and(|site| site.class() != OperandClass::Any)
        }
        Some(DirectFeedback::Element) => site.is_some_and(OperandKinds::element_admitted),
        Some(DirectFeedback::FieldSite(cache_site)) => {
            fields.is_none_or(|filled| filled(cache_site))
        }
        None => false,
    }
}

/// The direct run of the packed instruction `first` and `imm` (`WideInstruction::from_words`) in the running
/// frame: `Some(status)` where the arm completed it, `None` where the general step must run, which is every
/// case the frame form (activations, a materialized leaf), a returning record, the `this` binding, or the arm's
/// own decline takes.
///
/// # Safety
/// `cx` is the running lane's context.
pub(crate) unsafe fn direct(cx: *mut LaneContext, first: u64, imm: u64) -> Option<u64> {
    let raw = WideInstruction::from_words(first, u32::try_from(imm).ok()?)?;
    if raw.returns_from_frame() {
        return None;
    }
    let instruction = raw.without_return();
    let operation = direct_operation(instruction)?;
    // SAFETY: the running lane's context; the VM, frame and program are the ones `lane_in_place` dispatches.
    let (vm, frame, program) = unsafe { (&mut *(*cx).vm, (*cx).frame(), &*(*cx).code) };
    if let Some((value, base, ..)) = direct_run::set_field_store(Some(&operation)) {
        return unsafe { set_field(cx, program, instruction, value, base) };
    }
    if !frame_is_direct(cx, vm, instruction) {
        return None;
    }
    let mut arms = DirectFrame {
        vm,
        frame,
        instruction,
        program,
    };
    direct_run::run_direct(&operation, &mut arms).then_some(LANE_CALL_COMPLETED)
}

/// Whether the direct run may read the running frame: the lane holds no activation past it, no leaf call is pending,
/// and the instruction neither binds `this` nor writes the current `this`.
fn frame_is_direct(cx: *mut LaneContext, vm: &Vm, instruction: WideInstruction) -> bool {
    // SAFETY: the running lane's context.
    let leaf_called = !unsafe { (*cx).leaf.call }.is_null();
    let binds = instruction.op().binds_this() || instruction.writes_current_this();
    !vm.lane_stack.has_frames() && !leaf_called && !binds
}

/// The running frame as the direct arms read and write it: the VM, the frame's index, the packed record that
/// names the result register, and the program whose cache sites the named reads probe.
struct DirectFrame<'a> {
    vm: &'a mut Vm,
    frame: usize,
    instruction: WideInstruction,
    program: &'a ResidualProgram,
}

impl DirectArms for DirectFrame<'_> {
    /// A binary operator on two operands `Vm::number_binary` answers (Numbers, no user code), written by
    /// to its numeric local target or result register.
    fn binary(&mut self, left: Operand, right: Operand, operator: u32) -> bool {
        let (Some(left), Some(right)) = (left.register_index(), right.register_index()) else {
            return false;
        };
        let (left, right) = (
            self.vm.read(self.frame, left),
            self.vm.read(self.frame, right),
        );
        let Some(value) = self.vm.number_binary(operator, left, right) else {
            return false;
        };
        // A record naming a numeric local target writes the local, else its result register.
        match self.instruction.numeric_local_target() {
            Some(local) => self.vm.frames[self.frame].locals[local as usize] = value,
            None => self
                .vm
                .write(self.frame, self.instruction.result_register(), value),
        }
        true
    }

    /// An element read of a present dense element or a typed array's number (`element_read_kind`), written to the
    /// result register as the interpreter's `step_index_get` writes it. A key that is not a register declines.
    fn element_read(&mut self, base: Register, key: Operand) -> bool {
        let Some(key) = key.register_index() else {
            return false;
        };
        let (object, key) = (
            self.vm.read(self.frame, base),
            self.vm.read(self.frame, key),
        );
        let Some((value, _)) = self.vm.element_read_kind(object, key) else {
            return false;
        };
        self.vm
            .write(self.frame, self.instruction.result_register(), value);
        true
    }

    /// A store to a present dense element of a plain array (`store_present_element`), the interpreter's first
    /// `step_index_set` arm; any other store declines to the general path.
    fn element_write(&mut self, value: Register, base: Register, key: Register) -> bool {
        let (object, key, value) = (
            self.vm.read(self.frame, base),
            self.vm.read(self.frame, key),
            self.vm.read(self.frame, value),
        );
        let Some(index) = key.as_int().and_then(|index| usize::try_from(index).ok()) else {
            return false;
        };
        self.vm.store_present_element(object, index, value)
    }

    /// A named read of an object's own or prototype-held data field the cache site holds (`cached_field_hit`), the
    /// interpreter's `GetField` Atom arm without its getter, private-name and frame cases, which decline. A miss
    /// declines before the general read, which then probes the site again.
    fn get_field(&mut self, atom: Atom, base: FieldBase, cache_site: u16) -> bool {
        if base.local_index().is_some() || self.vm.is_private_name(atom) {
            return false;
        }
        let Some(register) = base.register_index() else {
            return false;
        };
        let object = self.vm.read(self.frame, register);
        if self
            .vm
            .cached_field_getter(object, atom, self.vm.field_cache_index(cache_site))
            .is_some()
        {
            return false;
        }
        self.vm.prepare_named_function_info_lookup(object, atom);
        let FieldCacheProbe::Hit(value) =
            self.vm.cached_field_hit(self.program, object, cache_site)
        else {
            return false;
        };
        self.vm
            .write(self.frame, self.instruction.result_register(), value);
        true
    }

    fn logical_not(
        &mut self,
        destination: Register,
        source: Register,
        truth: quench_runtime::staged::TruthRule,
    ) -> bool {
        let value = self.vm.logical_not_under(self.vm.read(self.frame, source), truth);
        self.vm.write(self.frame, destination, value);
        true
    }

    fn typeof_index(&mut self, destination: Register, source: Register) -> bool {
        self.query(destination, source, Vm::typeof_index_value)
    }
}

impl DirectFrame<'_> {
    /// A pure unary query of a register (`logical_not`, `typeof_index_value`), written to its destination.
    fn query(
        &mut self,
        destination: Register,
        source: Register,
        answer: fn(&Vm, Value) -> Value,
    ) -> bool {
        let value = answer(self.vm, self.vm.read(self.frame, source));
        self.vm.write(self.frame, destination, value);
        true
    }
}

/// A store to an own data field the site's entry holds (`cached_field_store_hit`, the interpreter's first `set_field_cached` arm) of a register's object or the fixed `this` (`fixed_this_in_lane`), in the innermost window, as the general step (`native_frames::in_innermost_frame`).
unsafe fn set_field(
    cx: *mut LaneContext,
    p: &ResidualProgram,
    instruction: WideInstruction,
    value: Register,
    base: Option<Register>,
) -> Option<u64> {
    Some(super::native_frames::in_innermost_frame(cx, || {
        // SAFETY: the running lane's context, its innermost body's state installed.
        let (vm, r) = unsafe { (&mut *(*cx).vm, (*cx).registers) };
        let object = match base {
            Some(base) => Some(r.get(base)),
            None => unsafe { super::fixed_this_in_lane(cx, r) },
        };
        if object.is_some_and(|object| {
            vm.cached_field_store_hit(
                p,
                object,
                instruction.atom_index(),
                r.get(value),
                instruction.cache_site_index(),
            )
        }) {
            LANE_CALL_COMPLETED
        } else {
            crate::compiled::LANE_CALL_MISSED
        }
    }))
    .filter(|status| *status == LANE_CALL_COMPLETED)
}
