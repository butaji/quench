//! The lane stack frames: pushing, spilling and reading activations.

use super::*;

#[quench_macros::ext(LaneStackOps2)]
impl LaneStack {
    /// Records a target of the running program's callee (`script_targets`), the cache
    /// growing up to what `policy` allows.
    fn remember_script_target(
        &mut self,
        target: ScriptCallTarget,
        policy: quench_runtime::MemoryPolicy,
    ) {
        self.resolved
            .script_targets
            .remember(target, script_call_targets(policy));
    }

    /// `remember_script_target` of another program's callee (`cross_targets`).
    fn remember_cross_target(
        &mut self,
        target: ScriptCallTarget,
        policy: quench_runtime::MemoryPolicy,
    ) {
        self.resolved
            .cross_targets
            .remember(target, script_call_targets(policy));
    }

    /// The target `function_targets` holds for a closure of `function` of `program` in this
    /// generation, or `cross_function_targets` for calls from another program, whose closure
    /// fields the caller rebinds.
    fn function_target(
        &self,
        program: ProgramId,
        function: u32,
        cross: bool,
    ) -> Option<ScriptCallTarget> {
        let targets = if cross {
            &self.resolved.cross_function_targets
        } else {
            &self.resolved.function_targets
        };
        let known = targets[function as usize & (FUNCTION_TARGETS - 1)];
        // A target made under other diagnostics (`Admission::DIAGNOSED`) is admitted by no link
        // test (`Admission::admits`): resolving it again would loop, so it is made anew.
        (known.generation() == self.generation
            && known.program() == program
            && known.function == function
            && (known.admission.0 ^ self.admission.0) & Admission::DIAGNOSED == 0)
            .then_some(known)
    }

    /// Record `target` in its set and as its function's (`function_targets`), or a `cross`
    /// one in the other programs' tables.
    fn remember_function_target(
        &mut self,
        target: ScriptCallTarget,
        cross: bool,
        policy: quench_runtime::MemoryPolicy,
    ) {
        let index = target.function as usize & (FUNCTION_TARGETS - 1);
        if cross {
            self.resolved.cross_function_targets[index] = target;
            self.remember_cross_target(target, policy);
        } else {
            self.resolved.function_targets[index] = target;
            self.remember_script_target(target, policy);
        }
    }

    /// The index of `method` in `forwarded_methods`, recording it when new, or
    /// `NO_FORWARDED_METHOD` once the index space is spent.
    fn forwarded_method_index(
        &mut self,
        method: quench_runtime::bytecode::ForwardedThisMethod,
    ) -> u16 {
        if let Some(index) = self
            .forwarded_methods
            .iter()
            .position(|known| *known == method)
        {
            return index as u16;
        }
        match u16::try_from(self.forwarded_methods.len()) {
            Ok(index) if index != NO_FORWARDED_METHOD => {
                self.forwarded_methods.push(method);
                index
            }
            _ => NO_FORWARDED_METHOD,
        }
    }

    /// Push `activation` onto the stack's reserved capacity, without `Vec::push`'s growth.
    ///
    /// # Safety
    /// The caller checked that the activations' capacity exceeds their length.
    #[inline(always)]
    unsafe fn push_activation(&mut self, activation: Activation, window: *mut Value) {
        match Self::header_flags(&activation, window) {
            Some(flags) => self.plain_header_below_window(activation, window, flags),
            // SAFETY: as this function's.
            None => unsafe { self.push_record_activation(activation, window) },
        }
    }

    /// Push a script activation of the lane's own window as a plain header instead of a record
    /// (one-frame-one-call.md F4); what a record would hold past the header goes to the side record
    /// its flags name (`lane_frames::Side`), which keeps the caller's program too.
    #[inline(always)]
    fn plain_header_below_window(
        &mut self,
        activation: Activation,
        window: *mut Value,
        flags: u64,
    ) {
        debug_assert!(self.plain_program_holds(activation.caller_program()));
        // The first plain activation over the records names their count to the proved calls above
        // it (`plain_room`), counted from its filled window. Every header's window is the lane
        // stack's, at least `CONTEXT` words, as the bound assumes.
        if self.plain.depth.get() == 0 {
            self.refresh_plain_bound(window.addr());
        }
        let ActivationKind::Script(script) = activation.kind() else {
            unreachable!()
        };
        let header = plain_header(&activation, script, flags);
        let side = lane_frames::Side::of(script, activation.caller_program(), flags);
        quench_runtime::staged::protocol::push_plain(
            &mut quench_runtime::staged::Concrete::new(std::ptr::null()),
            self.plain_frames_word() as u64,
            window.expose_provenance() as u64,
            header,
            u64::from(activation.caller_program().raw()),
        );
        if let Some(side) = side {
            self.sides.get_mut().push(side);
        }
    }

    /// Push an activation that no plain header holds as a record over the records, which seals the
    /// plain headers below it where they are (one-frame-one-call.md F4 (3)): no spill.
    ///
    /// # Safety
    /// The caller checked that the activations' capacity exceeds their length.
    #[cold]
    #[inline(never)]
    unsafe fn push_record_activation(&mut self, mut activation: Activation, window: *mut Value) {
        activation.window = window.addr();
        let frame_storage_bytes = activation.frame_storage_bytes();
        self.seal_plain();
        let records = self.records_mut();
        debug_assert!(
            records.len() < records.capacity(),
            "lane activations stay within capacity"
        );
        // SAFETY: the slot at `len` lies within capacity and is uninitialized; the top
        // covers it only once written.
        unsafe {
            records.push_unchecked(activation);
        }
        self.wasm_storage_bytes += frame_storage_bytes;
    }

    /// An emitted call's native header that Rust observed pops as the activation Rust keeps: the record a
    /// nested entry made of it (`spill_plain`), or the linked plain header (`native_frames::link_header`)
    /// with its side record.
    #[cold]
    pub(crate) fn pop_observed_header(&mut self) {
        let _ = self.pop_activation();
    }

    #[inline(always)]
    fn pop_activation(&mut self) -> Option<ActivationView> {
        // The innermost plain activation pops its header and side record where they are, with
        // no spill of the ones below and no record built (`lane_frames::pop_plain_frame`); it
        // holds no Wasm storage.
        if self.plain.depth.get() != 0 {
            // SAFETY: a plain activation runs, tested above.
            let returned = unsafe { self.pop_plain_frame() };
            self.drop_owned_from(self.activation_count());
            return Some(returned);
        }
        let activation = self.records_mut().pop()?;
        self.wasm_storage_bytes -= activation.frame_storage_bytes();
        let payload = self.pop_record_side(&activation);
        self.unseal_plain();
        self.drop_owned_from(self.activation_count());
        Some(ActivationView::of_record(&activation, payload))
    }

    /// Drops what the activations from index `depth` on owned, which completed: their loops'
    /// iterators, their `with` objects and eval records (a trap's check pops with its side
    /// record).
    #[inline(always)]
    pub(crate) fn drop_owned_from(&mut self, depth: usize) {
        if !self.iterators.is_empty() || !self.with_objects.is_empty() || !self.records.is_empty() {
            self.drop_owned_held_from(depth);
        }
    }

    #[cold]
    #[inline(never)]
    fn drop_owned_held_from(&mut self, depth: usize) {
        drop_owned_entries(&mut self.iterators, depth);
        drop_owned_entries(&mut self.with_objects, depth);
        drop_owned_entries(&mut self.records, depth);
    }

    /// Derive `activation_limit` from the activations' capacity, the guest calls the
    /// thread admits beyond the frames and activations already counted, and a due
    /// collection.
    #[inline(always)]
    fn refresh_activation_limit(&self) {
        let limit =
            if floor_in_lane().load(std::sync::atomic::Ordering::Relaxed) == COLLECTION_DUE_FLOOR {
                0
            } else {
                let admitted =
                    self.activation_count() + quench_runtime::stack::GuestCallGuard::remaining();
                // SAFETY: reads the capacity alone.
                unsafe { (*self.activation_records.get()).capacity() }.min(admitted)
            };
        self.activation_limit.set(limit);
        // Above depth 0 this clears the bound (`refresh_plain_bound`).
        self.refresh_plain_bound(self.values.top().addr());
    }

    /// The one depth check of a push: whether `more` activations fit under `activation_limit`
    /// (capacity, the guest-call budget and a due collection, `refresh_activation_limit`).
    #[inline(always)]
    fn admits_activations(&self, more: usize) -> bool {
        self.activation_count() + more <= self.activation_limit.get()
    }

    /// The activations still admitted past `pending` more (`admits_activations`).
    #[inline(always)]
    fn activations_left(&self, pending: usize) -> usize {
        self.activation_limit
            .get()
            .saturating_sub(self.activation_count() + pending)
    }

    /// Records `target` as a callee of the call record whose link is `link`, in the order
    /// first seen. The link names the latest callee, so a callee already recorded changes
    /// nothing: a polymorphic site's steady state only reads its record.
    fn note_site_callee(&self, link: &std::cell::Cell<u16>, target: crate::compiled::CallTarget) {
        let address = std::ptr::from_ref(link).addr();
        let noted = &self.noted[noted_slot(address, target.function)];
        if noted.get() == Some((address, target)) {
            return;
        }
        let mut sites = self.call_sites.borrow_mut();
        let site = sites.entry(address).or_default();
        if !site.contains(&target) {
            if site.len() == crate::compiled::tier_policy::POLYMORPHISM {
                site.remove(0);
                self.forget_noted();
            }
            site.push(target);
        }
        noted.set(Some((address, target)));
    }

    /// Notes whether the running lane run calls script functions (`LaneContext::script_calls`):
    /// while it does not, every cached call misses (`Admission::NO_SCRIPT_CALLS`).
    #[inline(always)]
    pub(crate) fn set_script_calls(&mut self, allowed: bool) {
        self.set_condition(Admission::NO_SCRIPT_CALLS, !allowed);
    }

    /// Whether the lane's admission admits script calls (`set_script_calls`).
    #[inline(always)]
    pub(crate) fn script_calls_allowed(&self) -> bool {
        self.refused & Admission::NO_SCRIPT_CALLS == 0
    }

    /// Whether the lane admits activating a script callee of `program` with no link to prove
    /// it (a getter, a native's callback, a body's call): script calls allowed, no construction
    /// pending and `program` the active one, in one compare of the admission word, the same
    /// word every link's admission is compared with; the diagnostics bit (`Admission::DIAGNOSED`) refuses only proved links.
    #[inline(always)]
    pub(crate) fn admits_program(&self, program: ProgramId) -> bool {
        (self.admission.0 & !Admission::DIAGNOSED) >> Admission::PROGRAM_SHIFT
            == program.raw() as u64
    }

    /// Whether any condition refuses every unlinked activation (`Admission::CONDITIONS`).
    #[inline(always)]
    fn refuses_any(&self) -> bool {
        self.refused & Admission::CONDITIONS != 0
    }

    /// Notes whether the tier's diagnostics count every entry (`Admission::DIAGNOSED`), which
    /// every lane run's start mirrors (`Vm::drive_lane`): while they do, no proved plain call
    /// runs. Changes nothing where it is already so.
    #[inline(always)]
    pub(crate) fn set_diagnosed(&mut self, diagnosed: bool) {
        if (self.refused & Admission::DIAGNOSED != 0) != diagnosed {
            self.set_condition(Admission::DIAGNOSED, diagnosed);
        }
    }

    /// Takes the proof (`Admission::UNPROVEN`) from every script call entry of `view`, whose
    /// entry cell just published a body: a proved call of it would skip the body.
    pub(crate) fn unprove_view_entries(&mut self, view: *const LaneView) {
        for entry in self
            .resolved
            .script_targets
            .entries
            .iter_mut()
            .filter(|entry| std::ptr::eq(entry.view, view))
        {
            entry.admission.0 |= Admission::UNPROVEN;
        }
    }

    /// Whether cached calls are refused (`set_refused`).
    #[inline(always)]
    fn refuses(&self) -> bool {
        self.refused & Admission::REFUSED != 0
    }

    /// The admission a script call target of `program` made now holds: this generation's, with
    /// the lane's diagnostics (`Admission::DIAGNOSED`), which every link test compares whole
    /// (`Admission::admits`); without them no link would hold under `QUENCH_TRACE=js-jit`.
    #[inline(always)]
    fn target_admission(&self, program: ProgramId) -> Admission {
        Admission(Admission::new(self.generation, program).0 | self.refused & Admission::DIAGNOSED)
    }

    /// The admission a target or memo made now holds: the lane's, without its conditions.
    #[inline(always)]
    fn current_admission(&self) -> Admission {
        Admission(self.admission.0 & !Admission::CONDITIONS)
    }
}

/// The plain header that records the script `activation` with its `flags`.
fn plain_header(
    activation: &Activation,
    script: &ScriptActivation,
    flags: u64,
) -> quench_runtime::staged::protocol::PlainHeader<u64> {
    quench_runtime::staged::protocol::PlainHeader::new(
        activation.call().expose_provenance() as u64,
        activation.caller_registers().0.expose_provenance() as u64,
        activation.caller_base().expose_provenance() as u64,
        activation.function(),
        script.argc,
        flags,
        script.callee.to_bits(),
    )
}
