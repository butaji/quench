//! Stores that meet an accessor: the setter runs as an activation of the lane.
use super::*;

use quench_runtime::vm::engine_types::SETTER_SITE_BITS;

/// `LaneStack::setter_sites`' word and bit of the site at cache index `site`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn setter_site_bit(site: usize) -> (usize, u64) {
    let bit = site % SETTER_SITE_BITS;
    (bit / u64::BITS as usize, 1 << (bit % u64::BITS as usize))
}

/// What the call of the returned `frame`, which completed with `value` and receiver `this`, yields
/// before a forwarder's or a promise's substitution: [[Construct]] of an ordinary constructor
/// its returned object, otherwise the receiver it allocated; a setter's store
/// (`Completion::Assigns`) the value stored, which the caller's register still holds.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn completed_value(
    vm: &Vm,
    frame: &ActivationView,
    completion: Completion,
    this: Value,
    value: Value,
) -> Value {
    match completion {
        // The construct family's completion row (`staged::call_construct::construct_value`).
        completion if completion.constructs() => Value::from_bits(
            quench_runtime::staged::call_construct::concrete_construct_value(
                value.to_bits(),
                this.to_bits(),
                vm.is_object_like(value),
            ),
        ),
        // SAFETY: the call record belongs to the caller's live view.
        Completion::Assigns | Completion::AssignsTrapped => {
            quench_runtime::staged::call_complete::concrete_call_result(
                frame.caller_registers().0.expose_provenance() as u64,
                quench_runtime::bytecode::Register::from_raw(unsafe { (*frame.call()).a }),
            )
        }
        // The instance initializer's result is discarded: the caller keeps the `this` it bound.
        Completion::InitializesThis => this,
        _ => value,
    }
}

/// The frame completion of an activation that neither constructs, settles a promise nor
/// steps an array: a setter's store keeps yielding the value stored, a proxy trap's access
/// owes its target's invariants (its side record's `payload`), and a generator's step its iterator
/// result, which a delegate's step makes fresh.
pub(crate) fn frame_completion(
    completion: Option<Completion>,
    payload: SidePayload,
) -> CallCompletion {
    match completion {
        Some(Completion::Assigns) => CallCompletion::Assigned,
        Some(Completion::ReadsTrapped | Completion::AssignsTrapped) => {
            CallCompletion::Trapped(payload.trap())
        }
        Some(generator) if generator.is_generator() => CallCompletion::Generator(
            quench_runtime::vm::generator::GeneratorResume::new(generator.reuses_result()),
        ),
        _ => CallCompletion::Value,
    }
}

#[quench_macros::ext(DispatchFastSettersVm)]
impl Vm {
    /// The general store's call of `setter` at `site` with `value` on `object`, which marks
    /// the site as one that meets a setter (`LaneStack::setter_sites`).
    pub(crate) fn call_stored_setter(
        &mut self,
        p: &ResidualProgram,
        site: u16,
        setter: Value,
        object: Value,
        value: Value,
    ) -> Result<Value, JsError> {
        let (word, bit) = setter_site_bit(self.field_cache_index(site));
        let sites = &mut self.lane_stack.setter_sites;
        if sites.is_empty() {
            sites.resize(SETTER_SITE_BITS / u64::BITS as usize, 0);
        }
        sites[word] |= bit;
        self.call_value(p, setter, object, &[value])
    }

    /// What a pushed call that completed with `value` yields to `destination` of frame
    /// `caller`: [[Construct]] of an ordinary constructor its returned object, otherwise the
    /// receiver it allocated; a setter's store the value stored, which the register holds.
    pub(crate) fn completed_call_value(
        &self,
        completion: &CallCompletion,
        caller: usize,
        destination: quench_runtime::bytecode::Register,
        value: Value,
    ) -> Value {
        match completion {
            // The construct family's completion row (`staged::call_construct::construct_value`).
            CallCompletion::Constructor(this) => Value::from_bits(
                quench_runtime::staged::call_construct::concrete_construct_value(
                    value.to_bits(),
                    this.to_bits(),
                    self.is_object_like(value),
                ),
            ),
            CallCompletion::Assigned
            | CallCompletion::Trapped(TrapCheck {
                access: TrapAccess::Store | TrapAccess::StrictStore,
                ..
            }) => self.read(caller, destination),
            CallCompletion::WasmExport(result) => self.wasm_export_result(value, *result),
            _ => value,
        }
    }
}
