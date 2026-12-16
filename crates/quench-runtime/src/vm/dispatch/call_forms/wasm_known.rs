//! The Wasm known-call forms of the general call lane: a known call of a Wasm program that does not return
//! from its frame runs its native entry where the tiers offer one, else pushes its frame for the loop.

use super::*;

impl Vm {
    /// A Wasm known call that does not return from its frame: its native entry where its tiers offer one, else
    /// the frame pushed for the loop.
    pub(super) fn call_known_wasm_frame(
        &mut self,
        p: &ResidualProgram,
        f: usize,
        i: WideInstruction,
        pc: usize,
    ) -> Result<StepResult, JsError> {
        // The native entry the lane makes first, by the same rule (`wasm_activation::enter_native`).
        let mut call = GeneralWasmCall {
            vm: self,
            f,
            i,
            offered: None,
            raised: None,
        };
        if let crate::staged::wasm_activation::NativeEntry::Ran(resumed) =
            crate::staged::wasm_activation::enter_native(
                &mut call,
                u32::from(i.known_function_index()),
            )
        {
            return resumed;
        }
        self.frames[f].pc = pc;
        self.frames[f].pc_is_resume = true;
        let (callee, call_guard) =
            self.push_wasm_frame(p, f, u32::from(i.known_function_index()), i.call_window())?;
        Ok(StepResult::PushFrame {
            destination: i.result_register(),
            callee,
            call_guard,
            completion: CallCompletion::Value,
        })
    }
}

/// A Wasm known call of the general loop, as the native entry rule (`wasm_activation::enter_native`) sees
/// it: frame `f`'s record `i`, the code the tiers offered for its callee, and what a native run raised,
/// which `left` raises.
struct GeneralWasmCall<'a> {
    vm: &'a mut Vm,
    f: usize,
    i: WideInstruction,
    offered: Option<std::rc::Rc<crate::vm::engine_types::CompiledProgram>>,
    raised: Option<JsError>,
}

impl crate::staged::wasm_activation::WasmNativeEntry for GeneralWasmCall<'_> {
    type Resume = Result<StepResult, JsError>;

    /// Never set aside: every call asks the tiers, and `offer_compiled` is where an interpreted run
    /// is answered `Interpret`.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn returns_to_register(&self) -> bool {
        false
    }

    /// The tiers' answer to this entry (`Vm::offer_compiled`, which runs `offer_entry` over the
    /// general loop's tiers and makes the compiles the entry makes due in place, a compile the
    /// lane left for included); never `Leave`.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn offer(&mut self, function: u32) -> crate::staged::wasm_activation::EntryOffer<()> {
        use crate::staged::wasm_activation::EntryOffer;
        self.vm
            .offer_compiled(self.f, function)
            .map_or(EntryOffer::Interpret, EntryOffer::Held)
            .keep(&mut self.offered)
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn enter_compiled(&mut self, function: u32) -> crate::staged::wasm_activation::NativeCall {
        use crate::staged::wasm_activation::NativeCall;
        let offered = self
            .offered
            .take()
            .expect("a native entry runs the code its tiers offered");
        match self
            .vm
            .run_offered(offered, self.f, function, self.i.call_window())
        {
            None => NativeCall::Declined,
            Some(Ok(value)) => NativeCall::Ran(value.to_bits()),
            Some(Err(error)) => {
                self.raised = Some(error);
                NativeCall::Left
            }
        }
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn left(&mut self) -> Self::Resume {
        Err(self.raised.take().expect("a native run that left raised"))
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn complete_call(&mut self, word: u64) -> Self::Resume {
        self.vm
            .write(self.f, self.i.result_register(), Value::from_bits(word));
        Ok(StepResult::Continue)
    }
}
