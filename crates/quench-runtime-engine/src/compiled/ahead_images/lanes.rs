//! Installing and rebinding a program's ahead-of-time images as the lanes that run them: the lane method an image supplies, its callees, and the call sites rebound to it.

use super::code_heap::CodeMemory;
use super::*;
use quench_runtime::folded_roots::FoldedRoots;

#[quench_macros::ext(CompiledAheadLanesVm)]
impl Vm {
    /// `function`'s body from the loaded images for this program, published as its lane body,
    /// linked to this VM at the address it runs. An image's base body installs nothing (`fbits9`):
    /// a function whose lane body this VM cannot take runs its records in the general loop.
    pub(crate) fn install_ahead_body(
        &mut self,
        unit: super::admission::CompiledUnit,
        program: &ResidualProgram,
        function: u32,
        entry: Option<u32>,
        generic: &[LaneExit],
    ) -> Option<Rc<PublishedLaneMethod>> {
        // The unit is the gate's proof that the trace range admits `function` (`admission::ahead_unit`).
        let _ = unit;
        let traced = quench_runtime::trace::Channel::AotLanes.on();
        let images = self.ahead_images_for_install(program, function, entry, generic, traced)?;
        let method = self.install_lane_method(program, &images, function, traced)?;
        if traced {
            trace_lane_census(program, &images, function);
        }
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
        function: u32,
        entry: Option<u32>,
        generic: &[LaneExit],
        traced: bool,
    ) -> Option<Rc<AheadImages>> {
        if entry.is_some() || !generic.is_empty() {
            if traced {
                eprintln!(
                    "aot-lanes: install function {function}: refused, entry {entry:?}, {} generic leaves",
                    generic.len()
                );
            }
            return None;
        }
        let Some(images) = self
            .program_state
            .programs
            .ahead_images(self.program_state.active_program, program)
        else {
            if traced {
                eprintln!(
                    "aot-lanes: install function {function}: refused, no image for the program"
                );
            }
            return None;
        };
        // An image's lane bodies test `== null` by the value's word alone (`VmFacts::html_dda` false in
        // `closed_lane_image`): a host that makes IsHTMLDDA objects (`document.all`) runs none of them.
        if self.vm_facts().html_dda {
            refuse_lane(
                function,
                "the host makes IsHTMLDDA objects, which the image's nullish tests assume absent",
            );
            return None;
        }
        Some(images)
    }

    /// The lane method `function` installs from `images`, where its trace range admits it. An image's base body does not
    /// run a lane activation (`fbits9`), so it installs nothing: a function without a usable lane body runs its records in
    /// the general loop, which resumes the lane at the next record it can take (`ExecutionMode::NativeOnly` admits that
    /// one step, `Vm::may_run_in_lane`).
    fn install_lane_method(
        &mut self,
        program: &ResidualProgram,
        images: &AheadImages,
        function: u32,
        traced: bool,
    ) -> Option<LaneMethod> {
        let lanes_allowed =
            super::admission::within_trace_range(quench_runtime::trace::Dev::AotLanes, function);
        let method = lanes_allowed
            .then(|| self.ahead_lane_method(program, images, function))
            .flatten();
        if method.is_none() && traced {
            eprintln!("aot-lanes: install function {function}: no lane body, its records step");
        }
        method
    }

    /// `function`'s lane body from `images`, linked at the address it will run.
    fn ahead_lane_method(
        &mut self,
        program: &ResidualProgram,
        images: &AheadImages,
        function: u32,
    ) -> Option<LaneMethod> {
        let refused = |why: &str| refuse_lane(function, why);
        let Some(linked_live) = images.linked.as_ref() else {
            refused("the image did not link");
            return None;
        };
        let Some(lane) = images
            .image
            .functions
            .get(function as usize)
            .and_then(|function| function.lane.as_ref())
        else {
            refused("the image holds no lane body for it");
            return None;
        };
        let Some(unit) = unit_of(
            program,
            function,
            images.facts.get_or_init(|| {
                quench_runtime::compile::aot_facts::analyze_as(program, images.image.world)
            }),
        ) else {
            refused("no unit");
            return None;
        };
        let (memory, roots) = self.place_ahead_lane(images, linked_live, function, lane)?;
        let facts =
            self.ahead_lane_facts(program, images, linked_live, function, lane, unit, roots);
        let method = lane_compile::finish_lane_method(memory, None, None, facts);
        if method.is_none() {
            refuse_lane(function, "finish_lane_method");
        }
        method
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
        match memory {
            Ok(memory) => Some((memory, roots.unwrap_or_default())),
            Err(error) => {
                refuse_lane(function, &format!("link_lane_at: {error}"));
                None
            }
        }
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
        // The heap values the code names are its roots, which its publication keeps alive; the
        // Number slots its guessed field reads read as tagged words retire it where they widen to
        // raw doubles (`fields`).
        let slots = guard_dependencies(&images.image, self, &lane.code);
        let holders = holder_dependencies(&images.image, self, &lane.code);
        lane_compile::LaneMethodFacts {
            stable: region_facts::StableFacts {
                roots,
                slots,
                holders,
                ..Default::default()
            },
            fields: Vec::new(),
            direct: Box::new([]),
            closed: lane_is_closed(program, &unit, function, &images.image),
            function,
            invalidation: linked.invalidation.clone(),
            tiers: self.program_state.programs.tiers(),
            fault_poll: lane.fault_poll,
            exits: lane_exit_table(lane),
            summary: None,
            // An image body dumps its linked code like a JIT body (`jit-dump`), for instruction-level profiles.
            clif: super::native_dump_directory().map(|_| String::new()),
            proven_calls: has_proven_calls(&images.image, function),
            unit,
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
                let direct = self.proven_callee(program, (function, site.pc), site.callee)?;
                admits_proven(program, site.callee, &direct).then_some((key, direct))
            })
            .collect()
    }

    /// Binds the record of the proven call at `pc` of `function` to `target`,
    /// the callee the VM's call of the site just resolved, where the record names another closure: the
    /// record's guard missed because the program made a new closure of the proven function, and its
    /// rows call this one by its entry from now on (`BoundCalls::bind`). Nothing where no loaded image
    /// proves the call, or `target` is no closure of the proven function.
    pub(crate) fn rebind_ahead_call(
        &mut self,
        program: &ResidualProgram,
        (function, pc): (u32, u32),
        (argc, target): (u16, crate::dispatch_fast::ScriptCallTarget),
    ) {
        let why = self.rebound_ahead_call(program, (function, pc), (argc, target));
        // The common answers (no proof of the site, the record already names the callee) are not traced: every helper call makes one.
        if (!matches!(why, "unproven-site" | "already-named")
            || quench_runtime::trace::Channel::AotLanes.on())
            && quench_runtime::trace::Channel::BodyLeave.on()
        {
            trace_rebind(function, pc, target.function, why);
        }
    }

    /// `rebind_ahead_call`, answering what it did.
    fn rebound_ahead_call(
        &mut self,
        program: &ResidualProgram,
        (function, pc): (u32, u32),
        (argc, target): (u16, crate::dispatch_fast::ScriptCallTarget),
    ) -> &'static str {
        let Some(images) = self
            .program_state
            .programs
            .ahead_images(self.program_state.active_program, program)
        else {
            return "no-image";
        };
        let Some(live) = images.linked.as_ref() else {
            return "unlinked";
        };
        // A call of a closed set has a record per function of the set: the one of the callee's function binds.
        let Some(key) = live.calls.key((function, pc, target.function)) else {
            return "unproven-site";
        };
        let mut direct = match self.rebound_callee((function, pc), (argc, target)) {
            Ok(direct) => direct,
            Err(why) => return why,
        };
        (direct.method, direct.body) = (None, None);
        if live.calls.names(key, direct.callee) {
            return if live.calls.refresh(key) {
                "refreshed"
            } else {
                "already-named"
            };
        }
        if !admits_proven(program, target.function, &direct) {
            return "not-admitted";
        }
        live.calls.bind(key, direct, self);
        "bound"
    }

    /// The direct callee a rebound call of `function` at `pc` binds to, in the lane view of the
    /// function, or why there is none.
    fn rebound_callee(
        &self,
        (function, pc): (u32, u32),
        (argc, target): (u16, crate::dispatch_fast::ScriptCallTarget),
    ) -> Result<DirectCallee, &'static str> {
        let Some(views) = self
            .program_state
            .programs
            .views_in_lane(self.program_state.active_program)
        else {
            return Err("no-views");
        };
        let Some(view) = views
            .get(function as usize)
            .and_then(quench_runtime::vm::program_store::derived_lane_view)
        else {
            return Err("no-view");
        };
        crate::dispatch_fast::direct_callee_in_lane(self, view, function, pc as usize, argc, target)
            .ok_or("no-direct")
    }

    /// Takes `images`, links them into this VM, and keeps them for the program they were
    /// compiled from, whenever it runs.
    pub fn load_ahead_images(&mut self, mut images: AheadImages) {
        let linked = live::install(&images.image, self);
        if let Err(why) = &linked
            && quench_runtime::trace::Channel::AotLanes.on()
        {
            eprintln!("aot-lanes: image did not link: {why}");
        }
        images.linked = linked.ok();
        // A linked image's bodies are compiled already: they enter under `--no-jit` too, as a
        // system-linked image's do (`load_linked_image`).
        // Their activations' `this` is no binding the lane checked, so the lane trusts none (`note_lane_this`).
        if images.linked.is_some() {
            self.program_state.programs.enable_ahead_lane_bodies();
            crate::dispatch_fast::retire_this_trust(self);
        }
        self.program_state.programs.add_ahead_images(images);
    }

    /// Keeps the image the system linker placed at `table` for the program it was compiled from
    /// (`AheadImages::of_linked`), once: `program`'s functions lower now, before any frame runs
    /// them, as the compile lowered them (`lower_native_js_module_for`), so its PCs are the image's.
    pub(crate) fn load_linked_image(
        &mut self,
        program: &ResidualProgram,
        table: &live::LinkedTable,
    ) -> Result<(), String> {
        if self.program_state.programs.has_linked_image(table) {
            return Ok(());
        }
        for index in 0..program.function_count() {
            program.lowered_function(index);
        }
        self.program_state
            .programs
            .add_ahead_images(AheadImages::of_linked(table)?);
        // The image's bodies are compiled already, so the gate that keeps runtime lane-body
        // compiles off on AArch64 (`enable_js_lane_methods`) does not apply to them.
        self.program_state.programs.enable_ahead_lane_bodies();
        crate::dispatch_fast::retire_this_trust(self);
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
        crossings: (0..lane.exits.sites.len())
            .map(|_| std::cell::Cell::new(0))
            .collect(),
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

/// `install_ahead_body`'s census trace: the function's name and its lane body's exit sites by fact.
fn trace_lane_census(program: &ResidualProgram, images: &AheadImages, function: u32) {
    let name = program
        .functions
        .get(function as usize)
        .and_then(|f| f.header().name.or(f.header().inferred_name))
        .and_then(|atom| program.atoms.get(atom as usize))
        .map_or("", |name| &name[..]);
    let mut facts = [0usize; quench_runtime::vm::fact_edge::ExitFact::NAMES.len()];
    let sites = images
        .image
        .functions
        .get(function as usize)
        .and_then(|f| f.lane.as_ref())
        .map_or(&[][..], |lane| &lane.exits.sites[..]);
    for site in sites {
        facts[site.fact as usize] += 1;
    }
    let census: Vec<_> = quench_runtime::vm::fact_edge::ExitFact::NAMES
        .iter()
        .zip(facts)
        .filter(|(_, count)| *count > 0)
        .collect();
    eprintln!(
        "aot-lanes: install function {function} ({name}): lane body, {} exit sites {census:?}",
        sites.len()
    );
}

/// `rebind_ahead_call`'s trace line: only a traced run reaches it, so it is kept out of the helpers' frames.
#[cold]
#[inline(never)]
fn trace_rebind(function: u32, pc: u32, callee: u32, why: &str) {
    eprintln!("QUENCH_REBIND function={function} pc={pc} callee={callee} {why}");
}
