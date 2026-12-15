//! Installing and rebinding a program's ahead-of-time images as the lanes that run them: the lane method an image supplies, its callees, and the call sites rebound to it.

use super::code_heap::CodeMemory;
use super::*;
use quench_runtime::folded_roots::FoldedRoots;

#[quench_macros::ext(CompiledAheadLanesVm)]
impl Vm {
    /// `function`'s body from the loaded images for this program, published as its lane body,
    /// linked to this VM at the address it runs. An image's base body installs nothing (`fbits9`):
    /// a function whose lane body this VM cannot take runs its records in the general loop.
    pub fn install_ahead_body(
        &mut self,
        unit: super::admission::CompiledUnit,
        program: &ResidualProgram,
        function: u32,
        entry: Option<u32>,
        generic: &[LaneExit],
    ) -> Option<Rc<PublishedLaneMethod>> {
        // The unit is the gate's proof that the trace range admits `function` (`admission::ahead_unit`).
        let _ = unit;
        let images = self.ahead_images_for_install(program, entry, generic)?;
        let method = self.ahead_lane_method(program, &images, function)?;
        let published = {
            let (mut facts, programs) = self.fact_watch();
            programs.publish_lane_method(method, &mut facts)
        }?;
        let linked_live: &LiveImage = images.linked.as_ref()?;
        for (key, callee) in self.ahead_callees(program, &images.image, function) {
            linked_live.calls.bind(key, callee, self);
        }
        Some(published)
    }

    /// The loaded images of `program` that `function`'s lane body may install from, or none: an entry
    /// or generic leave is no lane body this VM takes, and a host that makes IsHTMLDDA objects runs none.
    fn ahead_images_for_install(
        &self,
        program: &ResidualProgram,
        entry: Option<u32>,
        generic: &[LaneExit],
    ) -> Option<Rc<AheadImages>> {
        if entry.is_some() || !generic.is_empty() {
            return None;
        }
        let images = self.programs.ahead_images(self.active.program, program)?;
        // An image's lane bodies test `== null` by the value's word alone (`VmFacts::html_dda` false in
        // `closed_lane_image`): a host that makes IsHTMLDDA objects (`document.all`) runs none of them.
        if self.vm_facts().html_dda {
            return None;
        }
        Some(images)
    }

    /// `function`'s lane body from `images`, linked at the address it will run.
    /// An image's base body does not run a lane activation (`fbits9`), so it installs nothing: a function without a
    /// usable lane body runs its records in the general loop, which resumes the lane at the next record it can take
    /// (`ExecutionMode::NativeOnly` admits that one step, `Vm::may_run_in_lane`).
    fn ahead_lane_method(
        &mut self,
        program: &ResidualProgram,
        images: &AheadImages,
        function: u32,
    ) -> Option<LaneMethod> {
        let linked_live = images.linked.as_ref()?;
        let lane = images
            .image
            .functions
            .get(function as usize)
            .and_then(|function| function.lane.as_ref())?;
        let unit = unit_of(
            program,
            function,
            images.facts.get_or_init(|| {
                quench_runtime::compile::aot_facts::analyze_as(program, images.image.world)
            }),
        )?;
        let (memory, roots) = self.place_ahead_lane(images, linked_live, function, lane)?;
        let facts =
            self.ahead_lane_facts(program, images, linked_live, function, lane, unit, roots);
        lane_compile::finish_lane_method(memory, None, None, facts)
    }

    /// `lane`'s code and value table, placed and linked at the address it will run, with the heap
    /// values its code names: the roots its publication keeps alive.
    fn place_ahead_lane(
        &mut self,
        images: &AheadImages,
        linked: &LiveImage,
        function: u32,
        lane: &aot_image::LaneImage,
    ) -> Option<(CodeMemory, FoldedRoots)> {
        // The body is linked where it will run: its page- and displacement-relative fields are its
        // address's, so the placement comes first (`live::link_lane_at`). The value table follows
        // the code in the same block.
        let value_bytes = live::value_words(&images.image) * std::mem::size_of::<u64>();
        let stubs = live::stub_bytes_in_lane(&lane.code);
        let mut roots = None;
        let memory = super::code_heap::publishing("u-jit-lane", function as usize, || {
            CodeMemory::assemble(
                lane.code.code.len() + value_bytes + stubs,
                |address, out| {
                    roots = Some(live::link_lane_at(
                        &images.image,
                        self,
                        linked,
                        function,
                        address.addr() as u64,
                        out,
                    )?);
                    Ok(())
                },
            )
        });
        Some((memory.ok()?, roots.unwrap_or_default()))
    }

    /// The facts `function`'s lane body compiles under: its unit, the slots and holders its code folded,
    /// its image's exit leaves and proven calls, and the invalidation its image publishes through.
    fn ahead_lane_facts(
        &mut self,
        program: &ResidualProgram,
        images: &AheadImages,
        linked: &LiveImage,
        function: u32,
        lane: &aot_image::LaneImage,
        unit: lane_unit::Unit,
        roots: FoldedRoots,
    ) -> lane_compile::LaneMethodFacts {
        lane_compile::LaneMethodFacts {
            addresses_locals: program.function(function as usize).call_plan(program).addresses_locals,
            stable: self.lane_stable_facts(images, lane, roots),
            fields: Vec::new(),
            direct: Box::new([]),
            closed: lane_is_closed(program, &unit, function, &images.image),
            function,
            invalidation: linked.invalidation.clone(),
            tiers: self.programs.tiers(),
            fault_poll: lane.fault_poll,
            exits: lane_exit_table(lane),
            summary: None,
            // An image body dumps its linked code like a JIT body (`jit-dump`), for instruction-level profiles.
            clif: super::native_dump_directory().map(|_| String::new()),
            proven_calls: has_proven_calls(&images.image, function),
            unit,
        }
    }

    /// The stable facts of a lane body: the heap values its code names as roots, which its publication keeps alive,
    /// and the slots and holders it depends on; the slots its guessed field reads depend on retire it where they widen (`fields`).
    fn lane_stable_facts(
        &mut self,
        images: &AheadImages,
        lane: &aot_image::LaneImage,
        roots: FoldedRoots,
    ) -> region_facts::StableFacts {
        let slots = guard_dependencies(&images.image, self, &lane.code);
        let holders = holder_dependencies(&images.image, self, &lane.code);
        region_facts::StableFacts {
            roots,
            slots,
            holders,
            ..Default::default()
        }
    }

    /// The callees of `function`'s proven call sites (`AotImage::calls`) that bind now, each by its
    /// record's key: the closure each site resolved of the function the closed world proves it calls
    /// (`Vm::proven_callee`), where the site's row admits it (`admits_proven`). A site that binds
    /// nothing yet keeps refusing its calls to the VM's, whose call binds it (`rebind_ahead_call`).
    fn ahead_callees(
        &self,
        program: &ResidualProgram,
        image: &AotImage,
        function: u32,
    ) -> Vec<(usize, DirectCallee)> {
        image
            .calls
            .iter()
            .enumerate()
            .filter(|(_, site)| site.function == function)
            .filter_map(|(key, site)| {
                let direct = crate::compiled::lane_interface::proven_callee(self, program, (function, site.pc), site.callee)?;
                admits_proven(program, site.callee, &direct).then_some((key, direct))
            })
            .collect()
    }

    /// Binds the record of the proven call at `pc` of `function` to `target`,
    /// the callee the VM's call of the site just resolved, where the record names another closure: the
    /// record's guard missed because the program made a new closure of the proven function, and its
    /// rows call this one by its entry from now on (`BoundCalls::bind`). Nothing where no loaded image
    /// proves the call, or `target` is no closure of the proven function.
    pub fn rebind_ahead_call(
        &mut self,
        program: &ResidualProgram,
        (function, pc): (u32, u32),
        (argc, target): (u16, crate::compiled::lane_interface::ScriptCallTarget),
    ) {
        let Some(images) = self.programs.ahead_images(self.active.program, program) else {
            return;
        };
        let Some(live) = images.linked.as_ref() else {
            return;
        };
        // A call of a closed set has a record per function of the set: the one of the callee's function binds.
        let Some(key) = live.calls.key((function, pc, target.function)) else {
            return;
        };
        let Some(mut direct) = self.rebound_callee((function, pc), (argc, target)) else {
            return;
        };
        (direct.method, direct.body) = (None, None);
        if live.calls.names(key, direct.callee) {
            return;
        }
        if !admits_proven(program, target.function, &direct) {
            return;
        }
        live.calls.bind(key, direct, self);
    }

    /// The direct callee a rebound call of `function` at `pc` binds to, in the lane view of the
    /// function, or none.
    fn rebound_callee(
        &self,
        (function, pc): (u32, u32),
        (argc, target): (u16, crate::compiled::lane_interface::ScriptCallTarget),
    ) -> Option<DirectCallee> {
        let views = self.programs.views_in_lane(self.active.program)?;
        let view = views
            .get(function as usize)
            .and_then(quench_runtime::vm::program_store::derived_lane_view)?;
        crate::compiled::direct_callee::direct_callee_in_lane(self, view, function, pc as usize, argc, target)
    }

    /// Takes `images`, links them into this VM, and keeps them for the program they were
    /// compiled from, whenever it runs. Images that do not link are kept unlinked (their lane
    /// bodies do not install), and the link error is returned.
    pub fn load_ahead_images(&mut self, mut images: AheadImages) -> Result<(), String> {
        let (linked, outcome) = match live::install(&images.image, self) {
            Ok(linked_image) => (Some(linked_image), Ok(())),
            Err(error) => (None, Err(error)),
        };
        images.linked = linked;
        // A linked image's bodies are compiled already: they enter under `--no-jit` too, as a
        // system-linked image's do (`load_linked_image`).
        // Their activations' `this` is no binding the lane checked, so the lane trusts none (`note_lane_this`).
        if images.linked.is_some() {
            self.programs.enable_ahead_lane_bodies();
            crate::compiled::lane_interface::retire_this_trust(self);
        }
        self.programs.add_ahead_images(images);
        outcome
    }

    /// Keeps the image the system linker placed at `table` for the program it was compiled from
    /// (`AheadImages::of_linked`), once: `program`'s functions lower now, before any frame runs
    /// them, as the compile lowered them (`lower_native_js_module_for`), so its PCs are the image's.
    pub fn load_linked_image(
        &mut self,
        program: &ResidualProgram,
        table: &live::LinkedTable,
    ) -> Result<(), String> {
        if self.programs.has_linked_image(table) {
            return Ok(());
        }
        for index in 0..program.function_count() {
            program.lowered_function(index);
        }
        self.programs
            .add_ahead_images(AheadImages::of_linked(table)?);
        // The image's bodies are compiled already, so the gate that keeps runtime lane-body
        // compiles off on AArch64 (`enable_js_lane_methods`) does not apply to them.
        self.programs.enable_ahead_lane_bodies();
        crate::compiled::lane_interface::retire_this_trust(self);
        Ok(())
    }
}

/// Whether `image` proves a call that `function`'s code makes (`AotImage::calls`).
fn has_proven_calls(image: &AotImage, function: u32) -> bool {
    image.calls.iter().any(|site| site.function == function)
}

/// The leaves `lane`'s lowering laid out, each inlined one with the values it stores, as the body's table.
fn lane_exit_table(lane: &aot_image::LaneImage) -> ExitTable {
    ExitTable {
        sigs: lane.exits.sigs.clone(),
        sites: lane.exits.sites.clone(),
    }
}

/// Whether a lane body of `function` is closed (`LaneMethod::closed`): every call it makes that is no inlined frame's is a
/// proven one, which a direct caller's native frames admit as a JIT body's direct calls; its entry cell then publishes it,
/// which the proven calls of other image bodies enter. A body with any other call takes the VM's helper there.
fn lane_is_closed(
    program: &ResidualProgram,
    unit: &lane_unit::Unit,
    function: u32,
    image: &AotImage,
) -> bool {
    !crosses_bodies(unit, |pc| {
        !proven_sites(program, unit, function, &image.calls, pc).is_empty()
    })
}
