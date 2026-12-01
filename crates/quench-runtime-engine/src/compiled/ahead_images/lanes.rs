//! Installing and rebinding a program's ahead-of-time images as the lanes that run them: the lane method an image supplies, its callees, and the call sites rebound to it.

use super::*;

#[quench_macros::ext(CompiledAheadLanesVm)]
impl Vm {
    /// `function`'s body from the loaded images for this program, published as its lane body,
    /// linked to this VM at the address it runs. An image's base body installs nothing (`fbits9`):
    /// a function whose lane body this VM cannot take runs its records in the general loop.
    pub(crate) fn install_ahead_body(
        &mut self,
        unit: super::super::admission::CompiledUnit,
        program: &ResidualProgram,
        function: u32,
        entry: Option<u32>,
        generic: &[LaneExit],
    ) -> Option<Rc<PublishedLaneMethod>> {
        // The unit is the gate's proof that the trace range admits `function` (`admission::ahead_unit`).
        let _ = unit;
        let traced = quench_runtime::trace::Channel::AotLanes.on();
        if entry_refused(traced, function, entry, generic) {
            return None;
        }
        let Some(images) = self.programs.ahead_images(self.active_program, program) else {
            trace_no_image(traced, function);
            return None;
        };
        if self.html_dda_refused(function) {
            return None;
        }
        let lanes_allowed = super::super::admission::within_trace_range(
            quench_runtime::trace::Dev::AotLanes,
            function,
        );
        // An image's base body does not run a lane activation (`fbits9`), so it installs nothing:
        // a function without a usable lane body runs its records in the general loop, which
        // resumes the lane at the next record it can take (`ExecutionMode::NativeOnly` admits
        // that one step, `Vm::may_run_in_lane`).
        let Some(method) = lanes_allowed
            .then(|| self.ahead_lane_method(program, &images, function))
            .flatten()
        else {
            trace_no_lane_body(traced, function);
            return None;
        };
        self.publish_ahead_method(program, &images, function, method)
    }

    /// Refuses `function` when the host makes IsHTMLDDA objects: an image's nullish tests assume there are none.
    fn html_dda_refused(&self, function: u32) -> bool {
        if !self.vm_facts().html_dda {
            return false;
        }
        refuse_lane(
            function,
            "the host makes IsHTMLDDA objects, which the image's nullish tests assume absent",
        );
        true
    }

    /// Publishes the lane method an image supplies, and binds the image's callees to its call records.
    fn publish_ahead_method(
        &mut self,
        program: &ResidualProgram,
        images: &AheadImages,
        function: u32,
        method: LaneMethod,
    ) -> Option<Rc<PublishedLaneMethod>> {
        trace_installed_lane(program, images, function);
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

    /// The lane body's code of `size` bytes, linked at the address it is assembled at: its memory and
    /// the roots the link folds.
    fn assemble_lane_code(
        &mut self,
        images: &AheadImages,
        linked_live: &LiveImage,
        function: u32,
        size: usize,
    ) -> Option<(
        super::super::code_heap::CodeMemory,
        quench_runtime::folded_roots::FoldedRoots,
    )> {
        let mut roots = None;
        let memory = super::super::code_heap::publishing("u-jit-lane", function as usize, || {
            super::super::code_heap::CodeMemory::assemble(size, |address, out| {
                roots = Some(live::link_lane_at(
                    &images.image,
                    self,
                    linked_live,
                    function,
                    address.addr() as u64,
                    out,
                )?);
                Ok(())
            })
        });
        let memory = match memory {
            Ok(memory) => memory,
            Err(error) => {
                refuse_lane(function, &format!("link_lane_at: {error}"));
                return None;
            }
        };
        Some((memory, roots.unwrap_or_default()))
    }

    /// `function`'s lane body from `images`, linked at the address it will run.
    fn ahead_lane_method(
        &mut self,
        program: &ResidualProgram,
        images: &AheadImages,
        function: u32,
    ) -> Option<LaneMethod> {
        let (linked_live, lane, unit) = ahead_lane_parts(program, images, function)?;
        // The body is linked where it will run: its page- and displacement-relative fields are its
        // address's, so the placement comes first (`live::link_lane_at`). The value table follows
        // the code in the same block.
        let value_bytes = live::value_words(&images.image) * std::mem::size_of::<u64>();
        let stubs = live::stub_bytes_in_lane(&lane.code);
        let (memory, roots) = self.assemble_lane_code(
            images,
            linked_live,
            function,
            lane.code.code.len() + value_bytes + stubs,
        )?;
        // The heap values the code names are its roots, which its publication keeps alive; the
        // Number slots its guessed field reads read as tagged words retire it where they widen to
        // raw doubles (`fields`).
        let slots = guard_dependencies(&images.image, self, &lane.code);
        let holders = holder_dependencies(&images.image, self, &lane.code);
        let closed = closed_body(program, &unit, function, images);
        let stable = lane_region::StableFacts {
            roots,
            slots,
            holders,
            ..Default::default()
        };
        let facts =
            self.ahead_method_facts(images, linked_live, lane, (unit, function, closed, stable));
        let method = lane_compile::finish_lane_method(memory, None, None, facts);
        if method.is_none() {
            refuse_lane(function, "finish_lane_method");
        }
        method
    }

    /// The facts a lane method of `function` is published with: its unit and stable facts, its image
    /// lane's exits and fault poll, and what the image lets it call.
    fn ahead_method_facts(
        &self,
        images: &AheadImages,
        linked_live: &LiveImage,
        lane: &LaneImage,
        (unit, function, closed, stable): (lane_unit::Unit, u32, bool, lane_region::StableFacts),
    ) -> lane_compile::LaneMethodFacts {
        lane_compile::LaneMethodFacts {
            unit,
            stable,
            fields: Vec::new(),
            direct: Box::new([]),
            closed,
            function,
            invalidation: linked_live.invalidation.clone(),
            tiers: self.programs.tiers(),
            fault_poll: lane.fault_poll,
            exits: ahead_exit_table(lane),
            summary: None,
            // An image body dumps its linked code like a JIT body (`jit-dump`), for instruction-level profiles.
            clif: super::super::native_dump_directory().map(|_| String::new()),
            proven_calls: images
                .image
                .calls
                .iter()
                .any(|site| site.function == function),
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
            eprintln!(
                "QUENCH_REBIND function={function} pc={pc} callee={} {why}",
                target.function
            );
        }
    }

    /// `rebind_ahead_call`, answering what it did.
    fn rebound_ahead_call(
        &mut self,
        program: &ResidualProgram,
        (function, pc): (u32, u32),
        (argc, target): (u16, crate::dispatch_fast::ScriptCallTarget),
    ) -> &'static str {
        let Some(images) = self.programs.ahead_images(self.active_program, program) else {
            return "no-image";
        };
        let Some(live) = images.linked.as_ref() else {
            return "unlinked";
        };
        // A call of a closed set has a record per function of the set: the one of the callee's function binds.
        let Some(key) = live.calls.key((function, pc, target.function)) else {
            return "unproven-site";
        };
        let Some(views) = self.programs.views_in_lane(self.active_program) else {
            return "no-views";
        };
        let Some(view) = views
            .get(function as usize)
            .and_then(quench_runtime::vm::program_store::derived_lane_view)
        else {
            return "no-view";
        };
        let Some(mut direct) = crate::dispatch_fast::direct_callee_in_lane(
            self,
            view,
            function,
            pc as usize,
            argc,
            target,
        ) else {
            return "no-direct";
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
            self.programs.enable_ahead_lane_bodies();
            crate::dispatch_fast::retire_this_trust(self);
        }
        self.programs.add_ahead_images(images);
    }

    /// Keeps the image the system linker placed at `table` for the program it was compiled from
    /// (`AheadImages::of_linked`), once: `program`'s functions lower now, before any frame runs
    /// them, as the compile lowered them (`lower_native_js_module_for`), so its PCs are the image's.
    pub(crate) fn load_linked_image(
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
        crate::dispatch_fast::retire_this_trust(self);
        Ok(())
    }
}

/// The AotLanes trace of an installed lane body: its name and its exit sites by fact.
fn trace_installed_lane(program: &ResidualProgram, images: &AheadImages, function: u32) {
    if quench_runtime::trace::Channel::AotLanes.on() {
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
}

/// Whether `function`'s body is closed (`LaneMethod::closed`).
fn closed_body(
    program: &ResidualProgram,
    unit: &lane_unit::Unit,
    function: u32,
    images: &AheadImages,
) -> bool {
    // Closed (`LaneMethod::closed`): every call it makes that is no inlined frame's is a proven one, which a direct
    // caller's native frames admit as a JIT body's direct calls; its entry cell then publishes it, which the
    // proven calls of other image bodies enter. A body with any other call takes the VM's helper there.
    !crosses_bodies(unit, |pc| {
        !proven_sites(program, unit, function, &images.image.calls, pc).is_empty()
    })
}

/// The linked image, the lane body and the unit a lane method of `function` is made from; a missing
/// one is refused.
fn ahead_lane_parts<'a>(
    program: &ResidualProgram,
    images: &'a AheadImages,
    function: u32,
) -> Option<(&'a LiveImage, &'a LaneImage, lane_unit::Unit)> {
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
    Some((linked_live, lane, unit))
}

/// The exit table of an image's lane body: its leaves' signatures and sites, none crossed yet.
fn ahead_exit_table(lane: &LaneImage) -> ExitTable {
    ExitTable {
        sigs: lane.exits.sigs.clone(),
        sites: lane.exits.sites.clone(),
        crossings: (0..lane.exits.sites.len())
            .map(|_| std::cell::Cell::new(0))
            .collect(),
    }
}

/// Whether an install is refused for an entry or generic leaves, which it traces.
fn entry_refused(traced: bool, function: u32, entry: Option<u32>, generic: &[LaneExit]) -> bool {
    let refused = entry.is_some() || !generic.is_empty();
    if refused {
        trace_entry_refusal(traced, function, entry, generic);
    }
    refused
}

/// The trace of an install refused for its entry or its generic leaves.
fn trace_entry_refusal(traced: bool, function: u32, entry: Option<u32>, generic: &[LaneExit]) {
    if traced {
        eprintln!(
            "aot-lanes: install function {function}: refused, entry {entry:?}, {} generic leaves",
            generic.len()
        );
    }
}

/// The trace of an install whose image has no lane body for the function, so its records step.
fn trace_no_lane_body(traced: bool, function: u32) {
    if traced {
        eprintln!("aot-lanes: install function {function}: no lane body, its records step");
    }
}

/// The trace of an install refused for want of the program's image.
fn trace_no_image(traced: bool, function: u32) {
    if traced {
        eprintln!("aot-lanes: install function {function}: refused, no image for the program");
    }
}
