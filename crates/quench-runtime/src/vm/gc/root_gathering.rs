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
        self.programs.extend_roots(
            if rc { &mut *pins } else { &mut *roots },
            all_roots,
            self.heap.promotion_age(),
        );
        self.heap.extend_folded_roots(roots);
        roots.extend(self.wasm_js.roots());
        roots.extend(self.native_roots.live().iter().copied());
        roots.extend(self.typed_array_protos);
        self.append_prototype_roots(roots);
        self.append_global_lexical_roots(roots);
        self.append_builtin_constructor_roots(roots);
        self.append_intl_intrinsic_roots(roots);
        roots.extend(self.natives.roots());
        roots.extend(Some(self.main_realm).filter(|realm| !realm.is_null()));
        let kept_atoms = self.heap.kept_atom_roots(all_roots);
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
            self.realm.globals,
            self.object_proto,
            self.function_proto,
            self.promise_proto,
            self.promise_constructor,
            self.array_proto,
            self.array_buffer_proto,
            self.shared_array_buffer_proto,
            self.array_iterator_proto,
            self.typed_array_proto,
            self.data_view_proto,
            self.map_proto,
            self.set_proto,
            self.shadow_realm_proto,
            self.map_iterator_proto,
            self.set_iterator_proto,
            self.weak_map_proto,
            self.weak_set_proto,
            self.weak_ref_proto,
            self.finalization_registry_proto,
            self.iterator_proto,
            self.string_iterator_proto,
            self.regexp_string_iterator_proto,
            self.generator_proto,
            self.iterator_helper_proto,
            self.wrap_for_valid_iterator_proto,
            self.async_iterator_proto,
            self.async_generator_proto,
            self.async_from_sync_iterator_proto,
            self.regexp_proto,
            self.reused_iterator_result,
            self.shared_entry_pair,
            self.spare_await_state,
        ]);
    }

    fn append_global_lexical_roots(&self, roots: &mut Vec<Value>) {
        // The active realm's top-level lexical bindings, then every inactive realm's.
        roots.extend(self.realm.global_lexical_bindings.values().copied());
        roots.extend(
            self.realm
                .global_lexical_states
                .iter()
                .chain(
                    self.realm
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
            self.realm
                .intrinsics
                .builtin_prototypes
                .iter()
                .map(|((realm, _), prototype)| (realm, prototype)),
        );
        push_pair_roots(
            roots,
            self.realm
                .intrinsics
                .function_constructors
                .iter()
                .map(|((realm, _), constructor)| (realm, constructor)),
        );
        push_pair_roots(roots, self.realm.intrinsics.promise_constructors.iter());
        self.append_error_intrinsic_roots(roots);
        self.append_regexp_intrinsic_roots(roots);
    }

    /// The roots of each realm's Error intrinsics.
    fn append_error_intrinsic_roots(&self, roots: &mut Vec<Value>) {
        roots.extend(self.realm.intrinsics.error_intrinsics.iter().flat_map(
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
        roots.extend(self.realm.intrinsics.regexp_intrinsics.iter().flat_map(
            |(realm, intrinsics)| {
                [*realm, intrinsics.constructor, intrinsics.prototype]
                    .into_iter()
                    .chain(intrinsics.result_template.map(|template| template.anchor))
                    .chain(intrinsics.builtin_exec.get())
            },
        ));
    }

    fn append_intl_intrinsic_roots(&self, roots: &mut Vec<Value>) {
        push_pair_roots(
            roots,
            self.realm.intrinsics.intl_number_format_constructors.iter(),
        );
        push_pair_roots(
            roots,
            self.realm.intrinsics.intl_number_format_prototypes.iter(),
        );
        push_pair_roots(
            roots,
            self.realm
                .intrinsics
                .intl_number_format_fallback_symbols
                .iter(),
        );
        push_pair_roots(
            roots,
            self.realm.intrinsics.intl_collator_constructors.iter(),
        );
        push_pair_roots(roots, self.realm.intrinsics.intl_collator_prototypes.iter());
        push_pair_roots(
            roots,
            self.realm.intrinsics.intl_plural_rules_prototypes.iter(),
        );
        push_pair_roots(
            roots,
            self.realm
                .intrinsics
                .intl_datetime_format_constructors
                .iter(),
        );
        push_pair_roots(
            roots,
            self.realm.intrinsics.intl_datetime_format_prototypes.iter(),
        );
        push_pair_roots(
            roots,
            self.realm
                .intrinsics
                .intl_datetime_format_fallback_symbols
                .iter(),
        );
        push_pair_roots(
            roots,
            self.realm.intrinsics.intl_display_names_constructors.iter(),
        );
        push_pair_roots(
            roots,
            self.realm.intrinsics.intl_display_names_prototypes.iter(),
        );
        push_pair_roots(
            roots,
            self.realm
                .intrinsics
                .intl_duration_format_constructors
                .iter(),
        );
        push_pair_roots(
            roots,
            self.realm.intrinsics.intl_duration_format_prototypes.iter(),
        );
        push_pair_roots(
            roots,
            self.realm.intrinsics.intl_list_format_constructors.iter(),
        );
        push_pair_roots(
            roots,
            self.realm.intrinsics.intl_list_format_prototypes.iter(),
        );
        push_pair_roots(
            roots,
            self.realm
                .intrinsics
                .intl_relative_time_format_prototypes
                .iter(),
        );
        push_pair_roots(
            roots,
            self.realm.intrinsics.intl_segmenter_prototypes.iter(),
        );
        push_pair_roots(
            roots,
            self.realm
                .intrinsics
                .intl_segment_iterator_prototypes
                .iter(),
        );
        push_pair_roots(roots, self.realm.intrinsics.intl_segments_prototypes.iter());
        push_pair_roots(roots, self.realm.intrinsics.intl_locale_prototypes.iter());
    }

    fn append_iterator_roots(&self, roots: &mut Vec<Value>) {
        roots.extend(self.realm.intrinsics.iterator_prototypes.iter().flat_map(
            |(realm, prototypes)| {
                [
                    *realm,
                    prototypes.helper,
                    prototypes.wrapper,
                    prototypes.generator,
                    prototypes.async_generator,
                ]
            },
        ));
        roots.extend(self.test262_agent.roots());
        roots.extend(self.shared_async_waiters.iter().map(|w| w.promise));
        self.host_frame_roots(roots);
    }

    fn append_module_roots(&self, roots: &mut Vec<Value>) {
        roots.extend(
            self.realm.promise.rejection_notifications.iter().map(
                |notification| match notification {
                    super::promise::RejectionNotification::Unhandled(promise)
                    | super::promise::RejectionNotification::Handled(promise) => *promise,
                },
            ),
        );
        roots.extend(
            self.realm
                .promise
                .modules
                .values()
                .chain(self.realm.promise.module_replacements.values())
                .flat_map(ModuleRecord::roots),
        );
        roots.extend(self.realm.promise.module_sources.values().copied());
        roots.extend(
            self.realm
                .promise
                .dynamic_import_jobs
                .iter()
                .flat_map(super::module_graph::DynamicImportJob::roots),
        );
        for job in &self.realm.jobs {
            job.push_roots(roots);
        }
    }

    fn append_context_roots(&self, roots: &mut Vec<Value>) {
        roots.extend(self.realm.template_objects.values().copied());
        roots.extend(
            self.realm
                .intrinsics
                .arguments_objects
                .iter()
                .flat_map(|((global, _), template)| [*global, template.anchor]),
        );
        roots.extend(self.with_stack.iter().copied());
    }

    fn append_lane_roots(&self, roots: &mut Vec<Value>) {
        // A lane window is filled only up to its entry fill (`lane_fill_window`), and the windows
        // of the top activation and of a native's callee are scanned whole, so a register past
        // the fill may hold a stale word an earlier activation left: a Value whose record may
        // since have been freed. Window roots are therefore admitted only when they name a
        // record that is still occupied. A stale word naming a reused record keeps that record
        // one collection longer, which is safe; one naming a free record is dropped.
        let lane_start = roots.len();
        self.lane_stack.extend_roots(&self.programs, roots);
        self.lane_roots
            .iter()
            .for_each(|parked| parked.extend_roots(&self.programs, roots));
        let heap = &self.heap;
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
        roots.extend(std::iter::once(self.instanceof_has_instance_holder));
        roots.extend(self.active_call_roots.iter().copied());
        roots.extend(self.prepared_roots.iter().copied());
        roots.extend(self.symbol_registry.values().copied());
        roots.extend(self.well_known_symbols.values());
        roots.extend(self.typeof_names);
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
        for frame in &self.frames {
            // A missing map means the function uses a register form the liveness pass cannot
            // represent; keep the safe conservative scan for that activation.
            roots.extend([frame.env, frame.this]);
            roots.extend(frame.context.callee());
            roots.extend(frame.original_arguments.iter().copied());
            roots.extend(frame.locals.iter().copied());
            roots.extend(frame.dynamic_bindings.iter().map(|(_, value)| *value));
            match self.programs.residual(frame.program).and_then(|program| {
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
