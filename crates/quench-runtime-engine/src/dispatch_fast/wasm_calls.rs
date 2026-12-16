//! Wasm calls the lane enters as activations: statically known calls and reference calls. They run
//! the one call step JavaScript calls run (`staged::wasm_invoke`); this file is the lane's state the
//! step's Wasm frame runs on (`LaneCall`) and the lane's own steps.
use super::lane_stack_growth::LaneStackFull;
use super::*;
use quench_runtime::staged::machine::{Machine, MachineStage};
use quench_runtime::staged::wasm_activation::{
    self as activation, CallTarget, EntryOffer, NativeCall, WasmActivation, WasmNativeEntry,
    offer_entry,
};
use quench_runtime::vm::JsError;
use quench_runtime::vm::program_store::HandoffTiers;

#[path = "wasm_calls/callee_frames.rs"]
mod callee_frames;
#[path = "wasm_calls/js_imports.rs"]
mod js_imports;
#[path = "wasm_calls/activation_rules.rs"]
mod activation_rules;
use callee_frames::{fill_callee_window, running_instance_address};
use js_imports::{js_import_entry, js_import_of};

/// Whether a tier claims the function `callee` resolves to (`prologue_claimed`): its view's calls
/// enter the tier prologue, which a lane activation would bypass. `false` where `callee` does not
/// resolve, which activates nothing.
fn callee_claimed_by_tier(vm: &mut Vm, cx: *mut super::LaneContext, callee: Value) -> bool {
    // SAFETY: the running lane's context; its code is the caller's program.
    let code = unsafe { &*(*cx).code };
    let target = match vm.cross_call_entry(callee) {
        // SAFETY: as `Vm::script_call_entry`; the entry is copied before anything resolves.
        Some(entry) => unsafe { *entry },
        None => match vm.resolve_script_call_target(code, callee) {
            Some(target) => target,
            None => return false,
        },
    };
    // SAFETY: the program store keeps a resolved target's view alive with its program.
    super::inlined_views::prologue_claimed(unsafe { &*target.view })
}

/// The known call's handler, for the shared handler table.
pub(crate) const fn known_call_handler() -> LaneRow {
    lane_row!(lane_call_known)
}

/// The reference call's handler, for Wasm views.
pub(crate) const fn reference_call_handler() -> LaneRow {
    lane_row!(lane_call_wasm_reference)
}

/// A Wasm call as the lane makes it: the context, the caller's registers and record, and its
/// memory view. The rules of `staged::wasm_activation` decide the call over these primitives.
struct LaneCall<'a> {
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    i: &'a LaneInstruction,
    memory: MemoryView,
    /// The code the tiers offered for the callee (`WasmNativeEntry::offer`).
    offered: Option<std::rc::Rc<quench_runtime::vm::engine_types::CompiledProgram>>,
}

impl LaneCall<'_> {
    /// The callee's function index from the row of the indirect target the lane made just before
    /// this call (`IndirectSlot`), where this call is that target's next record and reads its
    /// register and reference unchanged, and the row names a function of the running instance (one
    /// instance record per environment and program, so its address decides). Otherwise `None`, and
    /// the reference is resolved from the heap. The slot is consumed either way.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn indirect_callee(&mut self) -> Option<u32> {
        // SAFETY: the context outlives the lane run.
        let slot = unsafe { (*self.cx).wasm_table.indirect };
        unsafe { (*self.cx).wasm_table.indirect.next = std::ptr::null() };
        if slot.next != self.ip
            || slot.register != Register::from_raw(self.i.b)
            || slot.reference != self.r.get(Register::from_raw(self.i.b)).to_bits()
        {
            return None;
        }
        let running = running_instance_address(self.cx);
        if running == 0 || slot.instance != running as u64 {
            return None;
        }
        u16::try_from(slot.entry).ok().map(u32::from)
    }

    /// Pushes the activation of the Wasm function `function`, whose window of `shape` starts at `window`
    /// on the lane stack; the caller's registers and record are kept for its return.
    #[inline]
    fn push_wasm_record(&self, vm: &mut Vm, function: u32, shape: ActivationShape, window: usize) {
        let frame_storage_bytes = shape.window_words().saturating_mul(std::mem::size_of::<Value>());
        // A call of this program's own functions (`lane_call_known`, `lane_call_wasm_reference`).
        let function_program = unsafe { (*self.cx).program };
        // SAFETY: capacity holds the activation; the window's start has not moved.
        unsafe {
            let stack = &mut vm.lane_stack;
            let at = stack.values.as_mut_ptr().wrapping_add(window);
            stack.push_activation(
                Activation::of_parts(
                    function,
                    self.ip,
                    (*self.cx).base,
                    self.r,
                    (*self.cx).program,
                    ActivationKind::Wasm {
                        memory: self.memory,
                        frame_storage_bytes,
                        program: function_program,
                        pc: 0,
                    },
                ),
                at,
            );
        }
    }
}

impl Machine for LaneCall<'_> {
    type Word = u64;

    quench_runtime::machine_operators! {}
}

quench_runtime::projection!(LaneCall<'_> => Concrete);

impl MachineStage for LaneCall<'_> {
    type Exit = JsError;

    quench_runtime::js_exit_operators! {}
}

impl WasmNativeEntry for LaneCall<'_> {
    type Resume = Resumed;
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn returns_to_register(&self) -> bool {
        self.i.returns_from_frame()
    }

    /// The lane makes no compile: one an entry makes due leaves for the general loop (`HandoffTiers`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn offer(&mut self, function: u32) -> EntryOffer<()> {
        let (vm, program) = (unsafe { vm(self.cx) }, unsafe { (*self.cx).program });
        offer_entry(
            &mut HandoffTiers {
                store: &mut vm.programs,
                program,
            },
            function,
        )
        .keep(&mut self.offered)
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn enter_compiled(&mut self, function: u32) -> NativeCall {
        // SAFETY: the window is the caller's registers, read into raw words before native code
        // runs, so before guest code could make the activations frames.
        let args = unsafe { call_window_in_lane(self.r, self.i) };
        let (program, env) = (unsafe { (*self.cx).program }, instance_env_in_lane(self.cx));
        let offered = self
            .offered
            .take()
            .expect("a native entry runs the code its tiers offered");
        let called = in_place_in_lane(self.cx, self.ip, |vm, _| {
            vm.run_offered_values(offered, program, env, function, args)
                .transpose()
        });
        match called {
            None => NativeCall::Left,
            Some(None) => NativeCall::Declined,
            Some(Some(value)) => NativeCall::Ran(value.to_bits()),
        }
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn left(&mut self) -> Resumed {
        Resumed::Exit(exit(self.cx, LaneExit::At((self.ip) as usize)))
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn complete_call(&mut self, word: u64) -> Resumed {
        let vm = unsafe { vm(self.cx) };
        // The caller's view is of the run's resolved binding, which its return reads again: the
        // callee may have grown the memory.
        let (binding, resolved) = unsafe { (*self.cx).resolved };
        let memory = if self.memory.bytes == resolved.bytes {
            let fresh = memory_view(vm, binding);
            unsafe { (*self.cx).resolved = (binding, fresh) };
            fresh
        } else {
            MemoryView::NONE
        };
        // SAFETY: guest code the callee ran may have made the activations frames, whose
        // registers the context then names.
        let r = unsafe {
            (*self.cx).memory = memory;
            (*self.cx).registers
        };
        r.set(Register::from_raw(self.i.a), Value::from_bits(word));
        let view = Carried {
            memory,
            integers: quench_runtime::value::IntegerEncoding::TAG,
            acc: Slot::of(Value::UNDEFINED),
        };
        Resumed::At(r, following(self.ip), view)
    }
}

/// The call of a known function of the program, or `None` where the lane leaves.
fn call_known_step(cx: *mut LaneContext, r: Registers, ip: Ip, i: &LaneInstruction, view: Carried) -> Option<Resumed> {
    let mut call = LaneCall { cx, r, ip, i, memory: view.memory, offered: None };
    quench_runtime::staged::wasm_invoke::step_call_known_of(&mut read_stage(cx), &mut call, i.b, (ImmediateLayout::call_window_base(i.imm()), ImmediateLayout::argument_count(i.imm())), Register::from_raw(i.a))
}

/// The reference call of a function of the running program, or `None` where the lane leaves.
fn call_reference_step(cx: *mut LaneContext, r: Registers, ip: Ip, i: &LaneInstruction, view: Carried) -> Option<Resumed> {
    let mut call = LaneCall { cx, r, ip, i, memory: view.memory, offered: None };
    quench_runtime::staged::wasm_invoke::step_call_reference_of(&mut read_stage(cx), &mut call, (ImmediateLayout::call_window_base(i.imm()), ImmediateLayout::argument_count(i.imm())), Register::from_raw(i.a))
}

miss_projection! { @lane
    /// A Wasm call to a function of the same program, through the one call step.
    fn lane_call_known<>(cx, r, ip, i, view)
        chain [ let Some(resumed) = call_known_step(cx, r, ip, i, view), else exit; resume resumed ]
}

miss_projection! { @lane
    /// A Wasm reference call (`call_ref`, or `call_indirect` past its target check) of a
    /// function of the running program and instance, entered as `lane_call_known` enters its
    /// callee. Validation proved the callee's type. Any other callee leaves for the general loop.
    fn lane_call_wasm_reference<>(cx, r, ip, i, view)
        chain [ let Some(resumed) = call_reference_step(cx, r, ip, i, view), else exit; resume resumed ]
}
