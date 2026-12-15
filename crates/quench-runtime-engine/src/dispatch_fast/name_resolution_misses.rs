//! Name resolution misses: loading and storing names, globals and their refresh paths.

use super::*;
use super::proof::sites::{prove_declared_binding, prove_name_table, prove_window_scope};
use super::rewrite::Why;

/// What a name miss's helper leaves its chain to do: continue as `Resumed`, or dispatch the sibling
/// the chain's `else` names.
enum NameMiss {
    Resumed(Resumed),
    Sibling,
}

/// The by-name load a `LoadName` handler runs for: a `LoadNameCall` also
/// writes its call's receiver, and a `LoadNameTypeof` reads an absent global as `undefined`.
pub(super) const LOAD_NAME: u8 = 0;

/// `LOAD_NAME` for `LoadNameCall`.
pub(super) const LOAD_NAME_CALL: u8 = 1;

/// `LOAD_NAME` for `LoadNameTypeof`.
pub(super) const LOAD_NAME_TYPEOF: u8 = 2;

/// What a by-name load's first run resolves its name to: the `name_row` instance its
/// record runs from then on, which holds the binding.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum NameResolution {
    /// The active realm's function for the native an internal name stands for
    /// (`Vm::intrinsic_natives`), which no binding can shadow and no scope affects.
    Native,
    /// The global `undefined`, which is non-writable and non-configurable and which no global
    /// lexical declaration may shadow (GlobalDeclarationInstantiation rejects a restricted
    /// global property): a read of it is always `undefined`.
    Undefined,
    /// A name the global object answers whenever no global lexical binding shadows it: a function
    /// whose unresolved names are global (`ProgramStore::names_are_global`) and resolve
    /// statically, and a name no internal binding owns. Static resolution rules out a `with`
    /// object, which the general search consults first.
    Global,
    /// An intrinsic name (`bytecode::is_intrinsic_name`), as the compiler emits for
    /// `{ __proto__: v }` or `super`: the native it stands for (`Vm::intrinsic_name_value`).
    Intrinsic,
    /// Any other name, which the general path resolves.
    General,
}

/// The by-name load `kind` runs for (`LOAD_NAME`).
#[inline(always)]
fn name_load_of(kind: u8) -> quench_runtime::staged::NameLoad {
    match kind {
        LOAD_NAME_CALL => quench_runtime::staged::NameLoad::Call,
        LOAD_NAME_TYPEOF => quench_runtime::staged::NameLoad::Typeof,
        _ => quench_runtime::staged::NameLoad::Read,
    }
}

/// The row a name resolved to one of the table cases runs from; `None` for a general name, which
/// takes `load_name_general_miss`.
#[inline(always)]
pub(super) fn name_table_row(resolution: NameResolution, load: quench_runtime::staged::NameLoad) -> Option<LaneRow> {
    match resolution {
        NameResolution::Native => Some(name_row::<FLAG_NAME_NATIVE>(load)),
        NameResolution::Undefined => Some(name_row::<FLAG_NAME_UNDEFINED>(load)),
        NameResolution::Global => Some(name_row::<FLAG_NAME_GLOBAL>(load)),
        NameResolution::Intrinsic => Some(name_row::<FLAG_NAME_INTRINSIC>(load)),
        NameResolution::General => None,
    }
}

miss_projection! {
    /// A by-name load's first run, the miss its generated row takes (`name_load_miss`): the VM's
    /// resolution of its name (`name_resolution`) fills the record, whose handler from then on
    /// is the row instance (`name_row`) holding the binding, or leaves every run to the general
    /// path. `KIND` is the load's (`LOAD_NAME`). A table case requickens to its row and takes the
    /// general step; a general name takes `load_name_general_miss`.
    #[inline(never)]
    pub(super) fn load_name_resolve_miss<KIND: u8>(cx, r, ip, i, view) chain [
        let load = name_load_of(KIND);
        let Some((bound, proof)) = prove_name_table(cx, Atom::from_raw(i.imm()), load), else sibling!(load_name_general_miss::<KIND>);
        step requicken(cx, ip, bound, Why::quicken(proof));
        general
    ]
}

miss_projection! {
    /// The general case of `load_name_resolve_miss`: a name no table case resolves. A name whose
    /// function keeps a window scope takes the scoped row; any other non-internal name takes the
    /// probe row, which settles the record after its first run. Any other name leaves the lane.
    #[inline(never)]
    pub(super) fn load_name_general_miss<KIND: u8>(cx, r, ip, i, view) chain [
        let load = name_load_of(KIND);
        step if let Some(proof) = prove_window_scope(cx) {
            requicken(cx, ip, name_row::<FLAG_SCOPE>(load), Why::quicken(proof));
            miss_fallback!(cx, r, ip, view, script_in);
        };
        let bound: LaneRow = match name_resolution(cx, i.imm()) {
            NameResolution::Native => name_row::<FLAG_NAME_NATIVE>(load),
            NameResolution::Undefined => name_row::<FLAG_NAME_UNDEFINED>(load),
            NameResolution::Global => name_row::<FLAG_NAME_GLOBAL>(load),
            NameResolution::Intrinsic => name_row::<FLAG_NAME_INTRINSIC>(load),
            NameResolution::General => {
                // SAFETY: the context's program outlives the lane run.
                let code = unsafe { &*(*cx).code };
                if code.function_get(running_function_in_lane(cx) as usize).is_some_and(|body| body.call_plan(code).holds_window_scope()) {
                    let scoped = name_row::<FLAG_SCOPE>(load);
                    requicken(cx, ip, scoped);
                    resume!(cx, general_step(cx, r, ip, Carried::script_in(cx, view)))
                }
                // Any other name's scope is a runtime fact, which the general path's read settles
                // (`name_probe_miss`).
                if !unsafe { vm(cx) }.atom_class(i.imm()).contains(AtomClass::INTERNAL) {
                    // The probe is the row's miss at `FLAG_PROBE` (`name_probe`), which settles the record after.
                    let probing = name_row::<{ lane_frame::FLAG_PROBE }>(load);
                    requicken(cx, ip, probing);
                    resume!(cx, general_step(cx, r, ip, Carried::script_in(cx, view)))
                }
                requicken(cx, ip, lane_row!(exit_lane));
                return exit(ip);
            }
        };
        requicken(cx, ip, bound);
        resume!(cx, general_step(cx, r, ip, Carried::script_in(cx, view)))
    }
}

/// The global value property `name_resolution` answers without a lookup.
pub(super) const UNDEFINED_GLOBAL: &str = "undefined";

/// `store_name_first_miss`'s outcome: `Sibling` where the name is global (`store_global_name_miss`
/// stores it); else the general step, which the record's row settles.
fn store_name_first_outcome(cx: *mut LaneContext, r: Registers, ip: Ip, i: &LaneInstruction, view: Carried) -> NameMiss {
    // SAFETY: the context's program outlives the lane run.
    let code = unsafe { &*(*cx).code };
    let vm = unsafe { vm(cx) };
    let function = running_function_in_lane(cx);
    let global = !vm.atom_class(i.imm()).contains(AtomClass::INTERNAL)
        && code.function_get(function as usize).is_some_and(|function| function.names_resolve_statically(code))
        && vm.programs.names_are_global(unsafe { (*cx).program });
    if global {
        return NameMiss::Sibling;
    }
    if let Some(proof) = prove_window_scope(cx) {
        let scoped = lane_frame::scoped_store_row();
        requicken(cx, ip, scoped, Why::quicken(proof));
        return NameMiss::Resumed(general_step(cx, r, ip, Carried::script(cx)));
    }
    requicken(cx, ip, lane_row!(exit_lane), Why::WIDEN);
    NameMiss::Resumed(general_step(cx, r, ip, Carried::script_in(cx, view)))
}

miss_projection! {
    /// A `StoreName` row's miss (`Miss::StoreNameFirst`), the name's first-run resolution: an
    /// assignment to a name the global object answers whenever no global lexical binding
    /// shadows it (as `name_resolution` decides for a read) takes
    /// `store_global_name_miss`, a `var`'s initializer too, which stores as one: the
    /// declaration made the property, and a lexical binding is never hinted. The record stays
    /// on its row, which stores through the hint this arm sets. Any other store always takes
    /// the general path.
    #[inline(never)]
    pub(super) fn store_name_first_miss<>(cx, r, ip, i, view) {
        // SAFETY: the context's program outlives the lane run.
        let code = unsafe { &*(*cx).code };
        let vm = unsafe { vm(cx) };
        let function = running_function_in_lane(cx);
        let global = !vm.atom_class(i.imm()).contains(AtomClass::INTERNAL)
            && code.function_get(function as usize).is_some_and(|function| function.names_resolve_statically(code))
            && vm.programs.names_are_global(unsafe { (*cx).program });
        if global {
            sibling!(store_global_name_miss, r, ip, Carried::script_in(cx, view))
        }
        if code.function_get(function as usize).is_some_and(|body| body.call_plan(code).holds_window_scope()) {
            let scoped = lane_frame::scoped_store_row();
            requicken(cx, ip, scoped);
            resume!(cx, general_step(cx, r, ip, Carried::script(cx)))
        }
        requicken(cx, ip, lane_row!(exit_lane));
        resume!(cx, general_step(cx, r, ip, Carried::script_in(cx, view)))
    }
}

script_handler! {
    /// The global name store past the row's hint (`global_name_store`): the global object's own
    /// writable data field, which becomes the hint where no realm declares the name lexically
    /// (`Vm::global_name_hintable`); any other store takes the general path, a shadowed name's
    /// from then on.
    #[inline(never)]
    pub(super) fn store_global_name_miss<>(cx, r, ip, i, view) {
        let vm = unsafe { vm(cx) };
        let (atom, globals) = (i.imm(), vm.realm.globals);
        // A lexical declaration of the name is never withdrawn, so its stores always take the
        // general path.
        if !vm.global_name_hintable(atom) {
            requicken(cx, ip, lane_row!(exit_lane));
            resume!(cx, general_step(cx, r, ip, Carried::script_in(cx, view)))
        }
        let Some(hint) = vm
            .own_data_field_hint::<true>(globals, atom)
            .filter(|hint| vm.hinted_own_field_store_hit(*hint, globals, r.get(i.a)))
        else {
            resume!(cx, general_step(cx, r, ip, Carried::script_in(cx, view)))
        };
        set_field_hint(cx, ip, hint);
        next!(cx, r, following(ip), Carried::script_in(cx, view))
    }
    // SAFETY: the context's program outlives the lane run.
    match vm.global_name_read(unsafe { &*(*cx).code }, i.imm(), i.c) {
        quench_runtime::vm::field_cache::GlobalNameRead::Value(_, hint) => {
            if let Some(hint) = hint {
                set_field_hint(cx, ip, hint);
            } else if !SCOPED && let Some((index, proof)) = prove_declared_binding(vm, atom) {
                // A declared name's read names its binding by index (`FLAG_NAME_LEXICAL`'s row),
                // which the global lexical bindings never move.
                set_field_hint(cx, ip, quench_runtime::vm::FieldCache::own(atom, quench_rows::SlotIndex::from_word(u32::from(index))));
                let load = name_load_of(KIND);
                requicken(cx, ip, name_row::<FLAG_NAME_LEXICAL>(load), Why::quicken(proof));
            }
        }
        quench_runtime::vm::field_cache::GlobalNameRead::Uninitialized => {}
        quench_runtime::vm::field_cache::GlobalNameRead::Miss => return NameMiss::Sibling,
    }
    NameMiss::Resumed(general_step(cx, r, ip, Carried::script_in(cx, view)))
}

miss_projection! {
    /// `name_row` of a global, past its record's hint: an
    /// initialized global lexical binding of
    /// the name, which the general path's search finds first there; else the global object's
    /// own data field, which becomes the hint (`Vm::own_data_field_hint`), or its cached field
    /// (`Vm::cached_field_hit`). Any other read takes `global_name_read_miss`, or the general
    /// path for an uninitialized binding. `typeof` (`LOAD_NAME_TYPEOF`) reads an absent name as
    /// `undefined`.
    #[inline(never)]
    pub(super) fn global_name_refresh_miss<KIND: u8, SCOPED: bool>(cx, r, ip, i, view) {
        // SAFETY: the context's program outlives the lane run.
        let code = unsafe { &*(*cx).code };
        let vm = unsafe { vm(cx) };
        let atom = i.imm();
        // A read the general path found past a scope that could declare the name holds only
        // until some scope does (`Vm::note_dynamic_scope_name`).
        if SCOPED && vm.scope.names.declared(atom) {
            requicken(cx, ip, lane_row!(exit_lane));
            resume!(cx, general_step(cx, r, ip, Carried::script_in(cx, view)))
        }
        match vm.global_name_read(code, atom, i.c) {
            quench_runtime::vm::field_cache::GlobalNameRead::Value(_, hint) => {
                if let Some(hint) = hint {
                    set_field_hint(cx, ip, hint);
                } else if !SCOPED
                    && let Some(index) = vm.realm.binding_index(atom)
                    && let Ok(index) = u16::try_from(index)
                    && index != NO_CALL_LINK
                {
                    // A declared name's read names its binding by index (`FLAG_NAME_LEXICAL`'s row),
                    // which the global lexical bindings never move.
                    set_field_hint(cx, ip, quench_runtime::vm::FieldCache::own(atom, index));
                    let load = match KIND {
                        LOAD_NAME_CALL => quench_runtime::staged::NameLoad::Call,
                        LOAD_NAME_TYPEOF => quench_runtime::staged::NameLoad::Typeof,
                        _ => quench_runtime::staged::NameLoad::Read,
                    };
                    requicken(cx, ip, name_row::<FLAG_NAME_LEXICAL>(load));
                }
            }
            quench_runtime::vm::field_cache::GlobalNameRead::Uninitialized => {}
            quench_runtime::vm::field_cache::GlobalNameRead::Miss => sibling!(global_name_read_miss::<KIND>, r, ip, Carried::script_in(cx, view)),
        }
        resume!(cx, general_step(cx, r, ip, Carried::script_in(cx, view)))
    }
}

/// `global_name_refresh_miss` past its lexical binding and global property: a global accessor's
/// getter, activated in the lane, or a plain global property, recorded in the site's entry; any
/// other read takes the general path.
fn global_name_read_resumed<const KIND: u8>(cx: *mut LaneContext, r: Registers, ip: Ip, i: &LaneInstruction, view: Carried) -> Resumed {
    let vm = unsafe { vm(cx) };
    let atom = Atom::from_raw(i.imm());
    let globals = vm.realm.globals;
    if let Some(getter) = vm.cached_field_getter(globals, atom, vm.field_cache_index(i.c)) {
        if !unsafe { hosts_script_calls_in_lane(cx) } {
            return general_step(cx, r, ip, Carried::script_in(cx, view));
        }
        // A binding of the global object's environment calls with an `undefined`
        // receiver.
        if KIND == LOAD_NAME_CALL {
            r.set(Register::from_raw(i.b), Value::UNDEFINED);
        }
        return Resumed::of_activation(activate_getter_in_lane(cx, r, ip, getter, globals, None), Carried::script_in(cx, view));
    }
    // A present data property records the site's entry as the general path's read
    // does (`Vm::field_miss_data_value`): the global object changes shape as Node's
    // lazy globals materialize, and a site that only walked would miss from then
    // on. Only a present one: that read answers an absent key as `[[Get]]` does,
    // where the binding raises. A global object no cache records (a dictionary
    // shape) still answers a present data property through its shape walk. An
    // absent name is `undefined` to `typeof` and raises in the general step.
    if let Some(Some(_)) = vm.plain_global_lookup(atom) {
        vm.field_miss_data_value(globals, atom, vm.field_cache_index(i.c));
    }
    general_step(cx, r, ip, Carried::script_in(cx, view))
}

miss_projection! {
    /// The global read past its lexical binding and global property (`global_name_read_resumed`).
    #[inline(never)]
    pub(super) fn global_name_read_miss<KIND: u8>(cx, r, ip, i, view) chain [
        resume global_name_read_resumed::<KIND>(cx, r, ip, i, view)
    ]
}
