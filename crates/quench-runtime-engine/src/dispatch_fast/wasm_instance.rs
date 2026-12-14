//! Lane handlers of a Wasm instance's state: its memory bindings, linear memory and globals, and
//! the heap callbacks of its vector rows. A non-memory instance binding and the SIMD operators run
//! as their staged rows (`Decoder::WasmState`, `Decoder::WasmVector`).
use super::*;
use quench_runtime::staged::wasm_instance::binding_get;
use quench_runtime::vm::wasm_global::InstanceBindings;

/// The instance binding's memory view, carried on from the record; `None` where the lane exits.
fn instance_binding_step(cx: *mut LaneContext, r: Registers, ip: Ip, i: &LaneInstruction, view: Carried) -> Option<Resumed> {
    let mut frame = lane_frame::LaneFrame::<ACC_NONE>::instance_state(cx, r, view);
    let mut stage = quench_runtime::staged::Concrete::new(std::ptr::null());
    let quench_runtime::staged::Step::Value(value) =
        quench_runtime::staged::step_instance_binding_of(&mut stage, &mut frame, i.a, i.imm())
    else {
        return None;
    };
    let memory = resolve_memory(cx, Value::from_bits(value));
    unsafe { (*cx).memory = memory };
    Some(Resumed::At(r, following(ip), Carried { memory, ..view }))
}

miss_projection! { @lane
    /// The instance-binding row of the function's memory register (`step_instance_binding_of`),
    /// then the install of the bound memory's view: the carried view and the lane context's memory
    /// follow the binding the row wrote.
    pub(crate) fn lane_instance_binding_memory<>(cx, r, ip, i, view)
        chain [ let Some(resumed) = instance_binding_step(cx, r, ip, i, view), else exit; resume resumed ]
}
/// The global bound in `binding` as its register encoding (`Vm::wasm_global_load`, the staged
/// rule), for the instance-state row of the lane context `context` (`WasmGlobals`). Anything but a
/// global binding answers `None`, which leaves the row to its general step.
///
/// # Safety
/// `context` is the running lane's context.
pub(crate) unsafe fn wasm_global_load(cx: *mut LaneContext, binding: Value) -> Option<Value> {
    let vm = unsafe { vm(cx) };
    vm.wasm_global_load(binding).ok()
}

/// Store `value` to the mutable global bound in `binding` (`Vm::wasm_global_store`, the staged
/// rule), for the lane context `cx`; `false` for a binding that is no mutable global, which the
/// row leaves to the general step that raises.
///
/// # Safety
/// `cx` is the running lane's context.
pub(crate) unsafe fn wasm_global_store(cx: *mut LaneContext, binding: Value, value: Value) -> bool {
    let vm = unsafe { vm(cx) };
    vm.wasm_global_store(binding, value).is_ok()
}

/// The value of the running instance's slot `slot` (`WasmInstanceBinding`) for the instance-state
/// row of the lane context `cx`: the environment's dense storage this run holds, else the
/// heap's read (`instance_slot_miss_in_lane`). `None` for a slot that holds no binding.
///
/// # Safety
/// `cx` is the running lane's context.
pub(crate) unsafe fn wasm_instance_slot(cx: *mut LaneContext, slot: u32) -> Option<Value> {
    let env = instance_env_in_lane(cx);
    let (known, storage) = unsafe { (*cx).walks.instance_slots };
    // SAFETY: `storage` is the dense storage of `known`, found this run, which no collection has run
    // since (`after_nested_collection_in_lane` drops it).
    let cached = if known == env && slot <= u32::from(u16::MAX) {
        unsafe {
            quench_runtime::tier_surface::EnvironmentRuns::read_storage(storage, slot as u16)
        }
    } else {
        None
    };
    cached.or_else(|| instance_slot_miss_in_lane(cx, env, slot))
}

/// The 16 bytes of the vector cell `value` (`Heap::v128`) for the vector rows of the lane context
/// `cx`; `None` where `value` is no vector.
///
/// # Safety
/// `cx` is the running lane's context.
pub(crate) unsafe fn wasm_vector_read(cx: *mut LaneContext, value: Value) -> Option<[u8; 16]> {
    let vm = unsafe { vm(cx) };
    vm.heap_reads().v128(value)
}

/// A fresh vector cell holding `bytes` for the vector rows of the lane context `cx`
/// (`Heap::alloc_v128`), noting the allocation as the hand handlers did.
///
/// # Safety
/// `cx` is the running lane's context.
pub(crate) unsafe fn wasm_vector_alloc(cx: *mut LaneContext, bytes: [u8; 16]) -> Option<Value> {
    let vm = unsafe { vm(cx) };
    let value = vm.allocate_v128(bytes);
    note_allocation(vm);
    Some(value)
}

/// The first read of `env` this run (or of a slot its storage does not
/// hold as a plain value): the heap's read, after which the run keeps `env`'s dense storage.
#[cold]
#[inline(never)]
fn instance_slot_miss_in_lane(cx: *mut LaneContext, env: Value, slot: u32) -> Option<Value> {
    let vm = unsafe { vm(cx) };
    let heap = vm.heap_reads();
    if let Some(storage) = heap
        .environment(env)
        .and_then(|record| heap.dense_environment_storage(record.slots))
    {
        unsafe { (*cx).walks.instance_slots = (env, storage) };
    }
    binding_get(&mut InstanceBindings { vm, env }, slot).map(Value::from_bits)
}
