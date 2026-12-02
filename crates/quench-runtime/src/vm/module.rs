use crate::Value;
use crate::module_identity::ModuleIdentity;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ModulePhase {
    Loading,
    Linking,
    /// Linked graph retained after a synchronous host declined async evaluation.
    Instantiated,
    Deferred,
    Evaluating,
    EvaluatingAsync,
    WaitingForDependencies,
    Evaluated,
    Errored,
}

impl ModulePhase {
    /// Whether the module's evaluation has begun and not finished.
    pub(crate) fn is_evaluating(self) -> bool {
        matches!(
            self,
            ModulePhase::Evaluating
                | ModulePhase::EvaluatingAsync
                | ModulePhase::WaitingForDependencies
        )
    }

    /// Whether the module's evaluation is still settling asynchronously.
    pub(crate) fn awaits_async_evaluation(self) -> bool {
        matches!(
            self,
            ModulePhase::EvaluatingAsync | ModulePhase::WaitingForDependencies
        )
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum ModuleOutcome {
    Pending(ModulePhase),
    Deferred(Value),
    Evaluated(Value),
    Errored(Value),
}

#[derive(Clone, Debug)]  // AUDIT(TOD-2542 #47) open work order (do it, then delete this comment; never delete it unfixed): carry the deferred namespace and pending namespace in the phase variants (EvaluatingAsync{pending_namespace, promise}); drop the duplicate fields.
pub(crate) struct ModuleRecord {
    pub(crate) outcome: ModuleOutcome,
    /// The single compiled program and binding environment for this module.
    pub(crate) program: Option<super::program_store::ProgramId>,
    /// Resolved identities in the compiled program's module-request order.
    pub(crate) resolved_requests: Vec<String>,
    deferred_namespace: Option<Value>,
    evaluation_promise: Option<Value>,
    waiters: Vec<Value>,
    pending_namespace: Option<Value>,
    async_cycle_root: Option<ModuleIdentity>,
}

impl ModuleRecord {
    pub(crate) fn loading(import_promise: Value) -> Self {
        Self {
            program: None,
            resolved_requests: Vec::new(),
            outcome: ModuleOutcome::Pending(ModulePhase::Loading),
            deferred_namespace: None,
            evaluation_promise: None,
            waiters: vec![import_promise],
            pending_namespace: None,
            async_cycle_root: None,
        }
    }

    pub(crate) fn evaluating_root(namespace: Value, import_promise: Value) -> Self {
        Self {
            program: None,
            resolved_requests: Vec::new(),
            outcome: ModuleOutcome::Pending(ModulePhase::Evaluating),
            deferred_namespace: None,
            evaluation_promise: None,
            waiters: vec![import_promise],
            pending_namespace: Some(namespace),
            async_cycle_root: None,
        }
    }

    pub(crate) fn evaluating_main(namespace: Value) -> Self {
        Self {
            program: None,
            resolved_requests: Vec::new(),
            outcome: ModuleOutcome::Pending(ModulePhase::Evaluating),
            deferred_namespace: None,
            evaluation_promise: None,
            waiters: Vec::new(),
            pending_namespace: Some(namespace),
            async_cycle_root: None,
        }
    }

    pub(crate) fn evaluating_static() -> Self {
        Self {
            program: None,
            resolved_requests: Vec::new(),
            outcome: ModuleOutcome::Pending(ModulePhase::Evaluating),
            deferred_namespace: None,
            evaluation_promise: None,
            waiters: Vec::new(),
            pending_namespace: None,
            async_cycle_root: None,
        }
    }

    pub(crate) fn materialized(namespace: Value) -> Self {
        Self {
            program: None,
            resolved_requests: Vec::new(),
            outcome: ModuleOutcome::Evaluated(namespace),
            deferred_namespace: None,
            evaluation_promise: None,
            waiters: vec![],
            pending_namespace: None,
            async_cycle_root: None,
        }
    }

    /// A statically requested module that is loaded but not yet linked.
    pub(crate) fn loading_static() -> Self {
        Self {
            outcome: ModuleOutcome::Pending(ModulePhase::Loading),
            ..Self::evaluating_static()
        }
    }

    pub(crate) fn deferred(namespace: Value) -> Self {
        Self {
            program: None,
            resolved_requests: Vec::new(),
            outcome: ModuleOutcome::Deferred(namespace),
            deferred_namespace: Some(namespace),
            evaluation_promise: None,
            waiters: Vec::new(),
            pending_namespace: None,
            async_cycle_root: None,
        }
    }

    pub(crate) fn phase(&self) -> ModulePhase {
        match self.outcome {
            ModuleOutcome::Pending(phase) => phase,
            ModuleOutcome::Deferred(_) => ModulePhase::Deferred,
            ModuleOutcome::Evaluated(_) => ModulePhase::Evaluated,
            ModuleOutcome::Errored(_) => ModulePhase::Errored,
        }
    }

    pub(crate) fn begin_linking(&mut self) -> bool {
        self.transition(ModulePhase::Loading, ModulePhase::Linking)
    }

    pub(crate) fn retain_instantiation(&mut self) {
        self.transition(ModulePhase::Linking, ModulePhase::Instantiated);
    }

    pub(crate) fn begin_evaluation(&mut self) -> bool {
        self.transition(ModulePhase::Linking, ModulePhase::Evaluating)
            || self.transition(ModulePhase::Instantiated, ModulePhase::Evaluating)
    }

    pub(crate) fn begin_deferred_evaluation(&mut self) -> Option<Value> {
        let ModuleOutcome::Deferred(namespace) = self.outcome else {
            return None;
        };
        // The deferred namespace is a distinct exotic object; linking allocates
        // the module's own namespace as the pending namespace.
        self.outcome = ModuleOutcome::Pending(ModulePhase::Evaluating);
        Some(namespace)
    }

    /// Leave a module reached only through a deferred request unevaluated
    /// until its deferred namespace is first observed.
    pub(crate) fn defer_evaluation(&mut self) -> bool {
        let (
            ModulePhase::Loading | ModulePhase::Linking | ModulePhase::Instantiated,
            Some(namespace),
        ) = (self.phase(), self.deferred_namespace)
        else {
            return false;
        };
        self.outcome = ModuleOutcome::Deferred(namespace);
        true
    }

    pub(crate) fn deferred_namespace(&self) -> Option<Value> {
        self.deferred_namespace
    }

    pub(crate) fn cache_deferred_namespace(&mut self, namespace: Value) {
        self.deferred_namespace = Some(namespace);
    }

    pub(crate) fn track_evaluation_promise(&mut self, promise: Value) {
        self.evaluation_promise = Some(promise);
    }

    pub(crate) fn evaluation_promise(&self) -> Option<Value> {
        self.evaluation_promise
    }

    pub(crate) fn pending_namespace(&self) -> Option<Value> {
        self.pending_namespace
    }

    pub(crate) fn async_cycle_root(&self) -> Option<&ModuleIdentity> {
        self.async_cycle_root.as_ref()
    }

    pub(crate) fn set_async_cycle_root(&mut self, root: ModuleIdentity) {
        self.async_cycle_root = Some(root);
    }

    pub(crate) fn cache_pending_namespace(&mut self, namespace: Value) {
        self.pending_namespace = Some(namespace);
    }

    /// The module's evaluation settles asynchronously, with `namespace` pending. Refused,
    /// leaving the record alone, unless its evaluation has begun and not finished: a module
    /// still loading or linking, or already evaluated, errored or deferred, is not one.
    pub(crate) fn begin_async_evaluation(
        &mut self,
        namespace: Value,
    ) -> Result<(), crate::JsError> {
        let phase = self.phase();
        if !phase.is_evaluating() {
            return Err(crate::JsError::validation(format!(
                "module is not evaluating ({phase:?})"
            )));
        }
        self.outcome = ModuleOutcome::Pending(ModulePhase::EvaluatingAsync);
        self.pending_namespace = Some(namespace);
        Ok(())
    }

    pub(crate) fn wait_for_dependencies(&mut self) -> bool {
        self.transition(ModulePhase::Evaluating, ModulePhase::WaitingForDependencies)
    }

    pub(crate) fn begin_after_dependencies(&mut self) -> bool {
        self.transition(ModulePhase::WaitingForDependencies, ModulePhase::Evaluating)
    }

    pub(crate) fn add_waiter(&mut self, import_promise: Value) -> bool {
        if !matches!(self.outcome, ModuleOutcome::Pending(_)) {
            return false;
        }
        self.waiters.push(import_promise);
        true
    }

    pub(crate) fn evaluate(&mut self, namespace: Value) -> Option<Vec<Value>> {
        if !matches!(
            self.phase(),
            ModulePhase::Evaluating | ModulePhase::EvaluatingAsync
        ) {
            return None;
        }
        self.outcome = ModuleOutcome::Evaluated(namespace);
        self.pending_namespace = None;
        self.evaluation_promise = None;
        Some(std::mem::take(&mut self.waiters))
    }

    pub(crate) fn evaluate_root(&mut self) -> Option<(Value, Vec<Value>)> {
        if self.phase() != ModulePhase::Evaluating {
            return None;  // AUDIT(TOD-2542 #47) open work order (do it, then delete this comment; never delete it unfixed): have evaluate and evaluate_root move the namespace out of the phase variant they leave, so both clear the same data.
        }
        let namespace = self.pending_namespace.take()?;
        self.outcome = ModuleOutcome::Evaluated(namespace);
        Some((namespace, std::mem::take(&mut self.waiters)))
    }

    pub(crate) fn fail(&mut self, reason: Value) -> Option<Vec<Value>> {
        if matches!(self.outcome, ModuleOutcome::Pending(_)) {
            self.outcome = ModuleOutcome::Errored(reason);
            self.pending_namespace = None;
            self.evaluation_promise = None;
            Some(std::mem::take(&mut self.waiters))
        } else {
            None
        }
    }

    /// Instantiation failure leaves the compiled graph unlinked, so the next
    /// import retries it. Only failures after evaluation starts are permanent.
    pub(crate) fn retry_instantiation(&mut self) -> Option<Vec<Value>> {
        if !matches!(self.phase(), ModulePhase::Loading | ModulePhase::Linking) {
            return None;
        }
        self.outcome = ModuleOutcome::Pending(ModulePhase::Loading);
        Some(std::mem::take(&mut self.waiters))
    }

    pub(crate) fn roots(&self) -> impl Iterator<Item = Value> {
        let outcome = match self.outcome {
            ModuleOutcome::Deferred(value)
            | ModuleOutcome::Evaluated(value)
            | ModuleOutcome::Errored(value) => Some(value),
            ModuleOutcome::Pending(_) => None,
        };
        outcome
            .into_iter()
            .chain(self.deferred_namespace)
            .chain(self.pending_namespace)
            .chain(self.evaluation_promise)
            .chain(self.waiters.iter().copied())
    }

    fn transition(&mut self, from: ModulePhase, to: ModulePhase) -> bool {
        if self.phase() != from {
            return false;
        }
        self.outcome = ModuleOutcome::Pending(to);
        true
    }
}

#[derive(Default)]
pub(crate) struct ModuleEvaluationStack(Vec<ModuleIdentity>);

impl ModuleEvaluationStack {
    pub(crate) fn members(&self) -> &[ModuleIdentity] {
        &self.0
    }

    pub(crate) fn contains(&self, module: &ModuleIdentity) -> bool {
        self.0.iter().any(|active| active == module)
    }

    pub(crate) fn enter(&mut self, module: ModuleIdentity) {
        self.0.push(module);
    }

    pub(crate) fn leave(&mut self, module: &ModuleIdentity) {
        debug_assert_eq!(self.0.last(), Some(module));
        self.0.pop();
    }

    pub(crate) fn cycle_to(&self, module: &ModuleIdentity) -> Option<&[ModuleIdentity]> {
        let start = self.0.iter().position(|active| active == module)?;
        Some(&self.0[start..])
    }
}

use crate::snapshot::Snap;

/// The snapshot tag of an errored module outcome (`ModuleOutcome`'s order: deferred, evaluated).
const OUTCOME_TAG_ERRORED: u8 = 2;

/// A snapshot (`crate::snapshot`) keeps a settled record: its outcome, program, resolved
/// requests and deferred namespace. A record still loading, linking or evaluating has waiters
/// and promises in flight, which a snapshot taken at rest never holds.
impl crate::snapshot::Snap for ModuleRecord {
    fn snap(&self, writer: &mut crate::snapshot::Writer) -> crate::snapshot::SnapshotResult<()> {
        let Self {
            outcome,
            program,
            resolved_requests,
            deferred_namespace,
            evaluation_promise,
            waiters,
            pending_namespace,
            async_cycle_root,
        } = self;
        let (tag, value) = match *outcome {
            ModuleOutcome::Deferred(value) => (0, value),
            ModuleOutcome::Evaluated(value) => (1, value),
            ModuleOutcome::Errored(value) => (OUTCOME_TAG_ERRORED, value),
            ModuleOutcome::Pending(_) => {
                return Err(crate::snapshot::SnapshotError::unsupported(
                    "a module being loaded or evaluated",
                ));
            }
        };
        if evaluation_promise.is_some()
            || !waiters.is_empty()
            || pending_namespace.is_some()
            || async_cycle_root.is_some()
        {
            return Err(crate::snapshot::SnapshotError::unsupported(
                "a module awaiting its evaluation",
            ));
        }
        writer.u8(tag);
        writer.value(value);
        program.snap(writer)?;
        resolved_requests.snap(writer)?;
        deferred_namespace.snap(writer)
    }

    fn unsnap(reader: &mut crate::snapshot::Reader<'_>) -> crate::snapshot::SnapshotResult<Self> {
        let outcome = match (reader.u8()?, reader.value()?) {
            (0, value) => ModuleOutcome::Deferred(value),
            (1, value) => ModuleOutcome::Evaluated(value),
            (OUTCOME_TAG_ERRORED, value) => ModuleOutcome::Errored(value),
            _ => {
                return Err(crate::snapshot::SnapshotError(
                    "invalid snapshot module outcome".into(),
                ));
            }
        };
        Ok(Self {
            outcome,
            program: Snap::unsnap(reader)?,
            resolved_requests: Snap::unsnap(reader)?,
            deferred_namespace: Snap::unsnap(reader)?,
            evaluation_promise: None,
            waiters: Vec::new(),
            pending_namespace: None,
            async_cycle_root: None,
        })
    }
}
