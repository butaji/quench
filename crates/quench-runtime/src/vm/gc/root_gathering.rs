use super::*;

impl Vm {
    pub(super) fn gather_roots(
        &mut self,
        roots: &mut Vec<Value>,
        pins: &mut Vec<Value>,
        rc: bool,
        all_roots: bool,
        external_roots: Vec<Value>,
    ) {
        self.program_state.programs.extend_roots(
            if rc { &mut *pins } else { &mut *roots },
            all_roots,
            self.core.heap.promotion_age(),
        );
        self.core.heap.extend_folded_roots(roots);
        roots.extend(self.object_tables.wasm_js.roots());
        roots.extend(self.call_stack.native_roots.live().iter().copied());
        roots.extend(self.prototypes.typed_array_protos);
        self.append_prototype_roots(roots);
        self.append_global_lexical_roots(roots);
        self.append_builtin_constructor_roots(roots);
        self.append_intl_intrinsic_roots(roots);
        roots.extend(self.core.natives.roots());
        roots.extend(Some(self.core.main_realm).filter(|realm| !realm.is_null()));
        let kept_atoms = self.core.heap.kept_atom_roots(all_roots);
        (if rc { &mut *pins } else { &mut *roots }).extend(kept_atoms);
        self.append_iterator_roots(roots);
        self.append_module_roots(roots);
        self.append_context_roots(roots);
        self.append_lane_roots(roots);
        self.append_symbol_roots(roots);
        self.append_startup_roots(roots, pins, rc, all_roots);
        self.append_frame_roots(roots);
        roots.extend(external_roots);
    }

    fn append_prototype_roots(&self, roots: &mut Vec<Value>) {
        roots.extend([
            self.core.realm.globals,
            self.prototypes.object_proto,
            self.prototypes.function_proto,
            self.prototypes.promise_proto,
            self.prototypes.promise_constructor,
            self.prototypes.array_proto,
            self.prototypes.array_buffer_proto,
            self.prototypes.shared_array_buffer_proto,
            self.iteration_prototypes.array_iterator_proto,
            self.prototypes.typed_array_proto,
            self.prototypes.data_view_proto,
            self.prototypes.map_proto,
            self.prototypes.set_proto,
            self.prototypes.shadow_realm_proto,
            self.iteration_prototypes.map_iterator_proto,
            self.iteration_prototypes.set_iterator_proto,
            self.prototypes.weak_map_proto,
            self.prototypes.weak_set_proto,
            self.prototypes.weak_ref_proto,
            self.prototypes.finalization_registry_proto,
            self.iteration_prototypes.iterator_proto,
            self.iteration_prototypes.string_iterator_proto,
            self.iteration_prototypes.regexp_string_iterator_proto,
            self.iteration_prototypes.generator_proto,
            self.iteration_prototypes.iterator_helper_proto,
            self.iteration_prototypes.wrap_for_valid_iterator_proto,
            self.iteration_prototypes.async_iterator_proto,
            self.iteration_prototypes.async_generator_proto,
            self.iteration_prototypes.async_from_sync_iterator_proto,
            self.prototypes.regexp_proto,
            self.shape_proofs.reused_iterator_result,
            self.shape_proofs.shared_entry_pair,
            self.shape_proofs.spare_await_state,
        ]);
    }

    fn append_global_lexical_roots(&self, roots: &mut Vec<Value>) {
        // The active realm's top-level lexical bindings, then every inactive realm's.
        roots.extend(self.core.realm.global_lexical_bindings.values().copied());
        roots.extend(
            self.core
                .realm
                .global_lexical_states
                .iter()
                .chain(
                    self.core
                        .realm
                        .parked
                        .iter()
                        .map(|parked| (&parked.global, &parked.state)),
                )
                .flat_map(|(global, state)| {
                    std::iter::once(*global).chain(state.bindings.values().copied())
                }),
        );
    }

    fn append_builtin_constructor_roots(&self, roots: &mut Vec<Value>) {
        push_pair_roots(
            roots,
            self.core
                .realm
                .intrinsics
                .builtin_prototypes
                .iter()
                .map(|((realm, _), prototype)| (realm, prototype)),
        );
        push_pair_roots(
            roots,
            self.core
                .realm
                .intrinsics
                .function_constructors
                .iter()
                .map(|((realm, _), constructor)| (realm, constructor)),
        );
        push_pair_roots(
            roots,
            self.core.realm.intrinsics.promise_constructors.iter(),
        );
        self.append_error_intrinsic_roots(roots);
        self.append_regexp_intrinsic_roots(roots);
    }

    /// The roots of each realm's Error intrinsics.
    fn append_error_intrinsic_roots(&self, roots: &mut Vec<Value>) {
        roots.extend(self.core.realm.intrinsics.error_intrinsics.iter().flat_map(
            |(realm, intrinsics)| {
                [
                    *realm,
                    intrinsics.constructor,
                    intrinsics.stack_getter,
                    intrinsics.stack_setter,
                    intrinsics.call_site_constructor,
                    intrinsics.call_site_prototype,
                ]
                .into_iter()
                .chain(intrinsics.host_formatter)
            },
        ));
    }

    /// The roots of each realm's RegExp intrinsics.
    fn append_regexp_intrinsic_roots(&self, roots: &mut Vec<Value>) {
        roots.extend(
            self.core
                .realm
                .intrinsics
                .regexp_intrinsics
                .iter()
                .flat_map(|(realm, intrinsics)| {
                    [*realm, intrinsics.constructor, intrinsics.prototype]
                        .into_iter()
                        .chain(intrinsics.result_template.map(|template| template.anchor))
                        .chain(intrinsics.builtin_exec.get())
                }),
        );
    }

    fn append_intl_intrinsic_roots(&self, roots: &mut Vec<Value>) {
        let intrinsics = &self.core.realm.intrinsics;
        for pairs in [
            &intrinsics.intl_number_format_constructors,
            &intrinsics.intl_number_format_prototypes,
            &intrinsics.intl_number_format_fallback_symbols,
            &intrinsics.intl_collator_constructors,
            &intrinsics.intl_collator_prototypes,
            &intrinsics.intl_plural_rules_prototypes,
            &intrinsics.intl_datetime_format_constructors,
            &intrinsics.intl_datetime_format_prototypes,
            &intrinsics.intl_datetime_format_fallback_symbols,
            &intrinsics.intl_display_names_constructors,
            &intrinsics.intl_display_names_prototypes,
            &intrinsics.intl_duration_format_constructors,
            &intrinsics.intl_duration_format_prototypes,
            &intrinsics.intl_list_format_constructors,
            &intrinsics.intl_list_format_prototypes,
            &intrinsics.intl_relative_time_format_prototypes,
            &intrinsics.intl_segmenter_prototypes,
            &intrinsics.intl_segment_iterator_prototypes,
            &intrinsics.intl_segments_prototypes,
            &intrinsics.intl_locale_prototypes,
        ] {
            push_pair_roots(roots, pairs.iter());
        }
    }

    fn append_iterator_roots(&self, roots: &mut Vec<Value>) {
        roots.extend(
            self.core
                .realm
                .intrinsics
                .iterator_prototypes
                .iter()
                .flat_map(|(realm, prototypes)| {
                    [
                        *realm,
                        prototypes.helper,
                        prototypes.wrapper,
                        prototypes.generator,
                        prototypes.async_generator,
                    ]
                }),
        );
        roots.extend(self.core.test262_agent.roots());
        roots.extend(
            self.job_queue
                .shared_async_waiters
                .iter()
                .map(|w| w.promise),
        );
        self.host_frame_roots(roots);
    }

    fn append_module_roots(&self, roots: &mut Vec<Value>) {
        roots.extend(
            self.core
                .realm
                .promise
                .rejection_notifications
                .iter()
                .map(|notification| match notification {
                    super::promise::RejectionNotification::Unhandled(promise)
                    | super::promise::RejectionNotification::Handled(promise) => *promise,
                }),
        );
        roots.extend(
            self.core
                .realm
                .promise
                .modules
                .values()
                .chain(self.core.realm.promise.module_replacements.values())
                .flat_map(ModuleRecord::roots),
        );
        roots.extend(self.core.realm.promise.module_sources.values().copied());
        roots.extend(
            self.core
                .realm
                .promise
                .dynamic_import_jobs
                .iter()
                .flat_map(super::module_graph::DynamicImportJob::roots),
        );
        for job in &self.core.realm.jobs {
            job.push_roots(roots);
        }
    }

    fn append_context_roots(&self, roots: &mut Vec<Value>) {
        roots.extend(self.core.realm.template_objects.values().copied());
        roots.extend(
            self.core
                .realm
                .intrinsics
                .arguments_objects
                .iter()
                .flat_map(|((global, _), template)| [*global, template.anchor]),
        );
        roots.extend(self.call_stack.with_stack.iter().copied());
    }

    fn append_lane_roots(&self, roots: &mut Vec<Value>) {
        // A lane window is filled only up to its entry fill (`lane_fill_window`), and the windows
        // of the top activation and of a native's callee are scanned whole, so a register past
        // the fill may hold a stale word an earlier activation left: a Value whose record may
        // since have been freed. Window roots are therefore admitted only when they name a
        // record that is still occupied. A stale word naming a reused record keeps that record
        // one collection longer, which is safe; one naming a free record is dropped.
        let lane_start = roots.len();
        self.lanes
            .lane_stack
            .extend_roots(&self.program_state.programs, roots);
        self.lanes
            .lane_roots
            .iter()
            .for_each(|parked| parked.extend_roots(&self.program_state.programs, roots));
        let heap = &self.core.heap;
        let mut kept = lane_start;
        for index in lane_start..roots.len() {
            let value = roots[index];
            if value.heap_reference().is_none() || heap.is_live(value) {
                roots[kept] = value;
                kept += 1;
            }
        }
        roots.truncate(kept);
    }

    fn append_symbol_roots(&self, roots: &mut Vec<Value>) {
        roots.extend(std::iter::once(
            self.shape_proofs.instanceof_has_instance_holder,
        ));
        roots.extend(self.call_stack.active_call_roots.iter().copied());
        roots.extend(self.call_stack.prepared_roots.iter().copied());
        roots.extend(self.atom_state.symbol_registry.values().copied());
        roots.extend(self.atom_state.well_known_symbols.values());
        roots.extend(self.atom_state.typeof_names);
    }

    fn append_startup_roots(
        &self,
        roots: &mut Vec<Value>,
        pins: &mut Vec<Value>,
        rc: bool,
        all_roots: bool,
    ) {
        // Old startup roots stay marked until a full collection, which takes them all. Under
        // counts they are pinned when taken, as a minor collection may free old records too.
        if all_roots || !self.startup_roots_old() {
            let startup = self.startup_intrinsic_roots();
            if rc {
                pins.extend(startup)
            } else {
                roots.extend(startup)
            }
        }
    }

    fn append_frame_roots(&self, roots: &mut Vec<Value>) {
        for frame in &self.call_stack.frames {
            // A missing map means the function uses a register form the liveness pass cannot
            // represent; keep the safe conservative scan for that activation.
            roots.extend([frame.env, frame.this]);
            roots.extend(frame.context.callee());
            roots.extend(frame.original_arguments.iter().copied());
            roots.extend(frame.locals.iter().copied());
            roots.extend(frame.dynamic_bindings.iter().map(|(_, value)| *value));
            match self
                .program_state
                .programs
                .residual(frame.program)
                .and_then(|program| {
                    crate::compile::liveness::RegisterMasks::for_collection(program, frame.function)
                }) {
                // A frame parked inside a call (`pc_is_resume`) is scanned at the call itself, not
                // the instruction after it: liveness before the call includes its callee and
                // argument registers, so the frame keeps them alive while the callee or native
                // runs and callers need not copy them into `active_call_roots`. The only register
                // live after the call but not before it is the call's destination, which holds
                // nothing the call reads and is written when the call returns.
                // Past the registers that hold raw words, not `Value`s (a Wasm function's).
                Some(masks) => {
                    let raw = self
                        .programs
                        .raw_register_masks(frame.program, frame.function);
                    masks.extend_live_except(
                        frame.source_instruction_pc(),
                        raw.as_deref(),
                        &frame.registers,
                        roots,
                    )
                }
                None => roots.extend(frame.registers.iter().copied()),
            }
        }
    }
}

/// Pushes both values of each `(key, value)` pair in iteration order.
fn push_pair_roots<'a>(
    roots: &mut Vec<Value>,
    pairs: impl Iterator<Item = (&'a Value, &'a Value)>,
) {
    roots.extend(pairs.flat_map(|(first, second)| [*first, *second]));
}
