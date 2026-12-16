//! The folded base body of a lane method: the region and facts a body's code folds, and the body built over them.

use super::*;
use crate::compiled::base_region::arg_facts::ArgFacts;
use crate::compiled::base_region::sites::distinct;
use quench_runtime::staged::add_plan::AddSite;

/// What a folded base body is built from: its region and callees, the facts its code folds and the observations its entry made.
pub(super) struct FoldedInputs {
    pub(super) region: LoopRegion,
    pub(super) callees: Callees,
    seen: Vec<Type>,
    folds: bool,
    site: SiteFacts,
    classes: Vec<ClassProto>,
    pub(super) invalidation: Invalidation,
    /// The argument facts the body's callers prove, which its entry need not test (`BodySpec::key`).
    pub(super) key: ArgFacts,
    /// The frame registers the parameters enter in (`BodySpec::param_registers`).
    param_registers: Vec<quench_runtime::bytecode::Register>,
}

#[quench_macros::ext(CompiledFoldedBodyVm)]
impl Vm {
    /// The region of `function`'s body, with the callees it calls and the facts its code folds (`FoldedInputs`).
    fn folded_inputs(
        &mut self,
        program: &ResidualProgram,
        function: u32,
        body: &quench_runtime::bytecode::Function,
        code: Vec<WideInstruction>,
        parameters: &[Value],
        direct: &dyn Fn(&Self) -> Vec<DirectCandidates>,
        key: ArgFacts,
    ) -> Option<FoldedInputs> {
        let masks: Option<&std::rc::Rc<RegisterMasks>> =
            program.shared_register_root_masks(function);
        // The region keeps the function's whole code (a function's span is all of it), which the rest reads back.
        let region =
            LoopRegion::of_function(code, self.programs.constants(self.active.program), masks)?;
        let seen = observed(parameters);
        let callees = self.stitch_callees(program, function, region.instructions(), &direct(self));
        // Where the VM and the program run specialized, the code holds Stable facts: stores run in place for the atoms no method cache names, prototype-held reads fold.
        let folds = self.specialized && program.specialized;
        let site = self.site_facts(
            folds,
            program,
            function,
            (region.instructions(), parameters),
            body,
        );
        let classes = self.class_prototypes(program, function, region.instructions(), parameters);
        Some(FoldedInputs {
            param_registers: parameter_registers(body),
            region,
            callees,
            seen,
            folds,
            site,
            classes,
            invalidation: Invalidation::default(),
            key,
        })
    }

    /// The base body of `function` over `inputs`, whose folds read the VM's caches (`Known`), specialized to the entry.
    fn build_folded_body(
        &self,
        program: &ResidualProgram,
        inputs: &FoldedInputs,
        (function, registers): (u32, u16),
        caller: &crate::compiled::lane_interface::LaneView,
    ) -> Result<(Body, PaidEntry), crate::compiled::Refusal> {
        let folds = inputs.folds;
        let reads = |site: u16| self.native_field_read_descriptors(site).into_iter().map(std::rc::Rc::new).collect::<Vec<_>>();
        let instanceofs = |pc: usize| self.instanceof_at(&inputs.site.constructors, pc);
        let adds = |site: u16, atom, chained| self.native_field_add(site, atom, chained);
        let fields = |site: u16| self.field_cache_filled(site);
        let known = Known {
            program,
            stitch: &self.programs.tiers().stitch,
            stores: folds,
            reads: folds.then_some(&reads as &dyn Fn(u16) -> Vec<std::rc::Rc<NativeFieldLoad>>),
            adds: folds.then_some(&adds as &dyn Fn(u16, Atom, bool) -> Option<AddSite>),
            constants: self.programs.constants(self.active.program),
            typeof_names: &self.atom.typeof_names,
            instanceofs: folds
                .then_some(&instanceofs as &dyn Fn(usize) -> Option<(Value, InstanceofFact)>),
            presences: folds.then_some(inputs.site.presences.as_slice()),
            fields: folds.then_some(&fields as &dyn Fn(u16) -> bool),
            globals: inputs.site.globals.as_ref(),
            classes: if folds {
                inputs.classes.as_slice()
            } else {
                &[]
            },
            shapes: &[],
            guards: &[],
        };
        self.build_known_body((function, registers), known, inputs, caller)
    }

    /// The constructor the `instanceof` at `pc` names, with the fact the VM holds of it (`held_instanceof_fact`), where it has one.
    fn instanceof_at(
        &self,
        constructors: &[Option<Value>],
        pc: usize,
    ) -> Option<(Value, InstanceofFact)> {
        constructors
            .get(pc)
            .copied()
            .flatten()
            .and_then(|constructor| {
                self.held_instanceof_fact(constructor)
                    .map(|fact| (constructor, fact))
            })
    }

    /// The typed array kind each element record in `region`'s header observed (`dispatch_fast::typed_element_kind`).
    fn typed_element_kinds(
        &self,
        function: u32,
        region: &LoopRegion,
    ) -> Vec<Option<quench_runtime::tier_surface::TypedArrayKind>> {
        self.programs
            .views_in_lane(self.active.program)
            .and_then(|views| views.get(function as usize))
            .and_then(quench_runtime::vm::program_store::derived_lane_view)
            .map(|view| {
                (region.header as usize..=region.backedge as usize)
                    .map(|pc| crate::compiled::lane_interface::typed_element_kind(view, pc))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The base body of `function` built over its `known` facts, with the entry's observations. Its widened rows
    /// are the site feedback that declines (`kinds`), as a loop's are: no leave list is read.
    fn build_known_body(
        &self,
        (function, registers): (u32, u16),
        known: Known<'_>,
        inputs: &FoldedInputs,
        caller: &crate::compiled::lane_interface::LaneView,
    ) -> Result<(Body, PaidEntry), crate::compiled::Refusal> {
        let pcs = inputs.region.header as usize..=inputs.region.backedge as usize;
        let specializations = self.region_specializations(function, pcs.clone());
        let observations = self.specializations().borrow();
        let observed = observations.observed_calls(function, pcs.clone());
        let spec = BodySpec {
            function,
            registers,
            known,
            realm: Some(self.realm_proof()),
            key: inputs.key,
            widened: &[],
            seen: &inputs.seen,
            kinds: &specializations,
            typed: &self.typed_element_kinds(function, &inputs.region),
            observed_args: &observed,
            param_registers: &inputs.param_registers,
        };
        let admit = |mut work: crate::compiled::lane_facts::EntryWork| {
            work.loop_work = work.loop_work.measured_at(caller);
            let local = work.amortizes(self.programs.tiers(), crate::compiled::admission::Tier::Base);
            PaidEntry::for_residual(caller.called_by_bodies(), local).ok_or(Refusal::NotAmortized)
        };
        // SAFETY: the callees' views and entry cells outlive the body that owns them (`DirectCallee`).
        let (body, paid) = unsafe {
            build_body(&inputs.region, &spec, &inputs.callees, crate::compiled::process_lane_helpers(), admit)
        }?;
        Ok((self.with_plan_subscriptions(function, pcs, &observed, body), paid))
    }

    /// What the interpreter's sites saw of their operands, as a region reads it (`region_facts`): a site whose result
    /// left int32 (an overflowing product) is planned widened up front, not learned leave by leave.
    fn region_specializations(&self, function: u32, pcs: std::ops::RangeInclusive<usize>) -> Vec<quench_rows::specialization::Specialization> {
        crate::compiled::lane_interface::region_operand_specializations(self, self.active.program, function, pcs)
    }

    /// The body with the feedback owners and the observed call dependencies it subscribes to.
    fn with_plan_subscriptions(
        &self,
        function: u32,
        pcs: std::ops::RangeInclusive<usize>,
        observed: &[(u32, quench_rows::specialization::Specialization)],
        body: Body,
    ) -> Body {
        Body {
            sites: self.plan_sites(function, pcs, &body.sites),
            arguments: observed.iter().map(|(_, spec)| spec.stamp().dependency).collect(),
            ..body
        }
    }

    /// The feedback owners a body subscribes to (`Body::sites`): those of the PCs its plan read, and those of its
    /// inlined callees' sites (`inlined`), a site whose owner gains a bit retiring the body.
    fn plan_sites(
        &self,
        function: u32,
        pcs: std::ops::RangeInclusive<usize>,
        inlined: &[u32],
    ) -> Box<[u32]> {
        distinct(
            self.site_owners(function, pcs)
                .iter()
                .copied()
                .chain(inlined.iter().copied()),
        )
    }
}

/// The frame registers `body`'s parameters enter in (`BodySpec::param_registers`).
fn parameter_registers(body: &quench_runtime::bytecode::Function) -> Vec<quench_runtime::bytecode::Register> {
    (0..body.params)
        .filter_map(|index| crate::compiled::region_facts::parameter_register(body, usize::from(index)))
        .collect()
}
