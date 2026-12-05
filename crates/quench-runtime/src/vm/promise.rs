use super::module::ModuleRecord;
use super::module_graph::DynamicImportJob;
use super::*;
use crate::HostExecutionContext;
use std::collections::VecDeque;

const PROMISE_CAPABILITY_RESOLVE: &str = "\0quench:promise-capability-resolve";
const PROMISE_CAPABILITY_REJECT: &str = "\0quench:promise-capability-reject";
use crate::{ModuleSource, module_identity::ModuleIdentity};

/// That SpeciesConstructor(promise, %Promise%) answers the realm's `%Promise%` for receivers
/// of one shape and prototype (`Vm::promise_species_proved`), held as a dependency: the walk
/// that proved it found `constructor` in a data slot of a prototype and the constructor's own
/// `@@species` holding the intrinsic getter, and both objects are watched prototypes whose
/// values it watches (`heap::watch_prototype_values`, holder then constructor): a write to their
/// slots retires a watch, and a change to the layout of a prototype up to the holder, or of the
/// constructor, retires one of its cells (`Vm::chain_cell`); either retires it, as does a
/// collection that frees one. A use reads no slot: a layout id, two watches and two cells.
pub(super) struct PromiseSpeciesProof {
    layout: u32,
    /// The cells of the chain from the receiver's prototype to the holder, and of the
    /// constructor, whose own `@@species` the proof read.
    cells: [crate::heap::ChainCell; 2],
    realm: Value,
    /// The holder's and the constructor's values the proof read: published while they hold.
    watches: [crate::heap::PrototypeValueWatch; 2],
}

/// That promises of one layout read `then` as plain data inherited from their prototype,
/// holding `then`: the receiver's layout fixes its own keys and prototype link, the
/// prototype's cell its layout (`Vm::chain_cell`), and the watch on the prototype's values
/// (`heap::watch_prototype_values`) those values, which a write to them retires.
pub(super) struct PromiseThenMemo {
    layout: u32,
    /// The holder's values, `then` among them: published while they hold.
    watch: crate::heap::PrototypeValueWatch,
    cell: crate::heap::ChainCell,
    realm: Value,
    then: Value,
}

/// Immutable arities derived from the same builtin definitions used for installation.
const NATIVE_LENGTHS: [Option<f64>; Native::COUNT as usize] = {
    let mut lengths = [None; Native::COUNT as usize];
    let mut index = 0;
    while index < lengths.len() {
        let Some(native) = Native::from_discriminant(index as u16) else {
            panic!("native discriminant");
        };
        lengths[index] = native_length_definition(native);
        index += 1;
    }
    lengths
};

pub(super) fn native_length(kind: Native) -> Option<f64> {
    NATIVE_LENGTHS[kind as usize]
}

mod capability;
mod constructor_read;
mod native_calls;
#[path = "native_lengths.rs"]
mod native_lengths;
mod reactions;
mod resolution;
mod species;
mod then;
pub(super) use then::ThenCapability;

pub(super) const fn native_length_definition(kind: Native) -> Option<f64> {
    if let Some(length) = super::string::string_native_length(kind) {
        return Some(length);
    }
    if let Some(length) = super::error::error_native_length(kind) {
        return Some(length);
    }
    if let Some(length) = super::finalization::finalization_native_length(kind) {
        return Some(length);
    }
    if let Some(length) = super::finalization::disposal_native_length(kind) {
        return Some(length);
    }
    if let Some(length) = super::wasm_js::wasm_js_native_length(kind) {
        return Some(length);
    }
    match native_lengths::ROW_LENGTHS[kind as usize] {
        Some(length) => Some(length as f64),
        None => None,
    }
}

#[quench_macros::test_visible]
pub(super) use crate::heap::{PromiseReaction, PromiseRecord, PromiseRejectionState, PromiseState};

#[derive(Clone, Copy, Debug)]
pub(super) enum RejectionNotification {
    Unhandled(Value),
    Handled(Value),
}

#[derive(Clone, Copy, Debug)]
pub(super) struct PromiseJob {
    /// The realm current when the reaction was queued, where the job runs.
    pub(super) realm: Value,
    pub(super) handler: Value,
    pub(super) next: Value,
    pub(super) rejected: bool,
    pub(super) value: Value,
    /// In one word (`StoredHostContext`): queued jobs had taken 64 bytes each, and doxbee-promise
    /// queued 25K at once.
    pub(super) execution_context: crate::heap::StoredHostContext,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct ThenableJob {
    /// The realm the job runs in: the one current when the thenable resolved its promise.
    pub(super) realm: Value,
    pub(super) then: Value,
    pub(super) thenable: Value,
    pub(super) promise: Value,
    pub(super) execution_context: crate::heap::StoredHostContext,
}

#[quench_macros::test_visible]
#[derive(Clone, Copy, Debug)]
pub(super) struct FinallyHandlerCallback {
    pub(super) handler: Value,
    pub(super) constructor: Value,
    pub(super) original_rejected: bool,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct FinallyContinuationCallback {
    pub(super) original_rejected: bool,
    pub(super) original: Value,
}

#[quench_macros::test_visible]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum AggregateMode {
    All,
    AllKeyed,
    Race,
    AllSettled,
    AllSettledKeyed,
    Any,
}

impl AggregateMode {
    pub(super) const fn is_all(self) -> bool {
        matches!(self, Self::All | Self::AllKeyed)
    }

    pub(super) const fn is_all_settled(self) -> bool {
        matches!(self, Self::AllSettled | Self::AllSettledKeyed)
    }

    pub(super) const fn is_keyed(self) -> bool {
        matches!(self, Self::AllKeyed | Self::AllSettledKeyed)
    }
}

#[quench_macros::test_visible]
#[derive(Clone, Debug)]
pub(super) struct AggregateRecord {
    pub(super) mode: AggregateMode,
    pub(super) output: Value,
    pub(super) resolve: Value,
    pub(super) reject: Value,
    pub(super) remaining: usize,
    pub(super) values: Vec<Value>,
    pub(super) called: Vec<bool>,
    pub(super) keys: Option<Vec<Value>>,
}

#[quench_macros::test_visible]
#[derive(Clone, Copy, Debug)]
/// A combinator element function's place in its aggregate. The aggregate itself is the
/// function's environment, which keeps it alive exactly as long as the function.
pub(super) struct AggregateJob {
    pub(super) index: usize,
    pub(super) rejected: bool,
}

#[quench_macros::test_visible]
#[derive(Default)]
pub struct PromiseRuntime {
    pub(super) rejection_notifications: VecDeque<RejectionNotification>,
    pub(super) last_rejection_id: u64,
    pub(super) finally_handler_callbacks: FxHashMap<Value, FinallyHandlerCallback>,
    pub(super) finally_continuation_callbacks: FxHashMap<Value, FinallyContinuationCallback>,
    pub(super) aggregates: FxHashMap<Value, AggregateRecord>,
    pub(super) aggregate_jobs: FxHashMap<Value, AggregateJob>,
    pub(super) reaction_capabilities: FxHashMap<Value, (Value, Value)>,  // AUDIT(TOD-2542 #71d) open work order (do it, then delete this comment; never delete it unfixed): replace this Value-keyed map with a record slab addressed by index, as the promise record does.
    pub(super) modules: FxHashMap<String, ModuleRecord>,
    /// Evaluated records a host holds back while it replaces them (`begin_module_replacement`).
    pub(super) module_replacements: FxHashMap<String, ModuleRecord>,
    pub(super) dynamic_import_jobs: Vec<DynamicImportJob>,
    pub(super) async_module_order: VecDeque<String>,
    /// A promise an async-evaluating module waits on has settled since module advancement
    /// last completed modules.
    pub(super) async_module_settled: bool,
    pub(super) module_sources: FxHashMap<ModuleIdentity, Value>,
    pub(super) waiting_static_modules: Vec<ModuleSource>,
    pub active_native: Vec<super::activation::NativeActivation>,
}

impl PromiseRuntime {
    /// Visits each `(owner, edge)` the promise job and combinator tables hold outside their
    /// owner's cell; a promise's own state is traced with its `Cell::Promise`. Plain loops per
    /// table: a chained iterator costs every edge a step through each nesting level.
    pub(super) fn for_each_owned_edge(&self, mut visit: impl FnMut(Value, Value)) {
        macro_rules! edges {
            ($table:expr, |$record:ident| $roots:expr) => {
                for (owner, $record) in &$table {
                    for root in $roots {
                        visit(*owner, root);
                    }
                }
            };
        }
        edges!(self.finally_handler_callbacks, |callback| [
            callback.handler,
            callback.constructor
        ]);
        edges!(self.finally_continuation_callbacks, |callback| [
            callback.original
        ]);
        edges!(self.aggregates, |record| {
            [record.output, record.resolve, record.reject]
                .into_iter()
                .chain(record.values.iter().copied())
                .chain(record.keys.iter().flatten().copied())
        });
        edges!(self.reaction_capabilities, |capability| [
            capability.0,
            capability.1
        ]);
    }
}

impl PromiseRuntime {
    /// A snapshot (`crate::snapshot`) is taken between jobs, with no module loading and no
    /// combinator or reaction in flight, so only the rejection numbering, the settled module
    /// records and the module sources carry over.
    pub(super) fn write_snapshot(
        &self,
        writer: &mut crate::snapshot::Writer,
    ) -> crate::snapshot::SnapshotResult<()> {
        let Self {
            rejection_notifications,
            last_rejection_id,
            finally_handler_callbacks,
            finally_continuation_callbacks,
            aggregates,
            aggregate_jobs,
            reaction_capabilities,
            modules,
            module_replacements,
            dynamic_import_jobs,
            async_module_order,
            module_sources,
            waiting_static_modules,
            active_native,
            async_module_settled,
        } = self;
        let pending = [
            (
                "a rejection notification",
                rejection_notifications.is_empty(),
            ),
            (
                "a finally callback",
                finally_handler_callbacks.is_empty() && finally_continuation_callbacks.is_empty(),
            ),
            (
                "a promise combinator",
                aggregates.is_empty() && aggregate_jobs.is_empty(),
            ),
            ("a reaction capability", reaction_capabilities.is_empty()),
            (
                "a module being replaced",
                module_replacements.is_empty() && async_module_order.is_empty(),
            ),
            (
                "a module load",
                dynamic_import_jobs.is_empty() && waiting_static_modules.is_empty(),
            ),
            ("a settled async module", !async_module_settled),
            ("a native activation", active_native.is_empty()),
        ];
        if let Some((what, _)) = pending.iter().find(|(_, empty)| !empty) {
            return Err(crate::snapshot::SnapshotError::unsupported(what));
        }
        writer.u64(*last_rejection_id);
        crate::snapshot::Snap::snap(modules, writer)?;
        crate::snapshot::Snap::snap(module_sources, writer)
    }

    pub(super) fn read_snapshot(
        reader: &mut crate::snapshot::Reader<'_>,
    ) -> crate::snapshot::SnapshotResult<Self> {
        Ok(Self {
            last_rejection_id: reader.u64()?,
            modules: crate::snapshot::Snap::unsnap(reader)?,
            module_sources: crate::snapshot::Snap::unsnap(reader)?,
            ..Self::default()
        })
    }
}
