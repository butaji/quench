//! Ahead images: AOT and native images, their recipes, regexps and published programs.

use super::*;

/// A numeric function compiled ahead of time: position-independent code with the relocations
/// that link it, and what its entry returns. It is the same lowering as the live JIT's
/// (`lower_numeric_region`); loading links it into the artifact the JIT publishes.
#[derive(Debug)]
pub struct NumericImage {
    pub code: crate::vm::jit_backend::relocatable_code::RelocatableCode,
    pub params: usize,
    pub number_result: NativeNumberResult,
}

/// Publication owns future entry; active runs and direct callers own code leases.
/// Retirement unlinks entry without releasing code that execution or recovery uses.
/// Guest locator validity and exact exits remain separate obligations.
pub type PublishedLaneMethod = crate::code_dependencies::PublishedCode<LaneMethod>;

/// A program's ahead-of-time image, and its link into this process once a VM loads it.
impl AheadImages {
    /// Whether the image's value table names the closure of `function` (`HeapValueRecipe::ClosureOf`).
    pub fn names_closure(&self, function: u32) -> bool {
        self.image
            .heap_values
            .iter()
            .any(|recipe| matches!(recipe, HeapValueRecipe::ClosureOf(found) if *found == function))
    }
}

pub struct AheadImages {
    pub image: AotImage,
    /// The programs (by number) checked against it, and whether each is it.
    pub known: std::cell::RefCell<Vec<(u32, bool)>>,
    /// The image placed in the loading VM's executable memory; `None` where it did not link.
    pub linked: Option<LiveImage>,
    /// The address of the entry table the system linker placed it at, for an image of the executable (`of_linked`).
    pub placed: Option<usize>,
    /// The program's closed-world facts, which shaped its lane bodies' units (`unit_of`): the
    /// compile's, or derived once again from the program where the image was read from a file.
    pub facts: std::cell::OnceCell<AotFacts>,
}

/// A program's AOT image: what all three linkers consume.
pub struct AotImage {
    /// The program the image is valid for (`ahead_images::fingerprint`) and the build it came from.
    pub fingerprint: u64,
    pub build_id: u64,
    /// How closed the program is (`aot_facts::world`) as its compile found: its facts derive
    /// again from this (`aot_facts::analyze_as`).
    pub world: crate::compile::aot_facts::World,
    /// By function id, ascending; every function of the program has one.
    pub functions: Vec<AotFunction>,
    /// The shapes the code folds, by `Symbol::Shape` key.
    pub shapes: Vec<ShapeRecipe>,
    /// The heap values the code folds, by `Symbol::HeapValue` key.
    pub heap_values: Vec<HeapValueRecipe>,
    /// Atom texts by `Symbol::Atom` key (atom numbers are per VM).
    pub atoms: Vec<Box<str>>,
    /// The `(function, pc)` labels of `Symbol::BasePc` keys.
    pub labels: Vec<(u32, u32)>,
    /// The calls the closed world proves that bodies make by their callee's entry, by `Symbol::CallRecord` key.
    pub calls: Vec<CallSite>,
    /// A Wasm program's stitched rows, which the instance's Wasm tier links in place of stitching.
    pub wasm: Option<WasmRows>,
    /// The native searches of the program's RegExp literals (`aot_image::regexps`).
    pub regexps: Vec<AotRegexp>,
}

/// A RegExp literal's native search in an image: its pattern's key (`quench_regexp::backtrack::native::AheadKey`)
/// and its code, which names no address (`regexp_native::compile`), so it runs wherever it is placed.
pub struct AotRegexp {
    pub key: quench_regexp::backtrack::native::AheadKey,
    pub code: Box<[u8]>,
}

/// A Wasm program's rows in its image (`compiled::wasm_image`): the memory slot their entry reads
/// (`WasmEntry`'s base and length), and by function index its rows, `None` where it has none. A row's
/// absolute words name run-time addresses by relocation: only `Symbol::EntryCell`, a callee's entry cell.
pub struct WasmRows {
    pub memory_slot: Option<u32>,
    pub functions: Vec<Option<RelocatableCode>>,
}

/// An image linked into this process: its code placed and every symbol resolved.
pub struct LiveImage {
    /// Every base and lane body, placed once; the addresses below point into it. None for an image
    /// the system linker placed in the executable (`linked`).
    pub _code: Option<CodeMemory>,
    /// The image's one invalidation word, which every body's invalidation points read; it lives
    /// as long as the code, and every lane body published from the image retires through it
    /// (`Vm::install_ahead_body`), so a broken fact of any one stops every fold.
    pub invalidation: Invalidation,
    /// The records the direct rows of proven calls read in place, and their bindings; they live as
    /// long as the code.
    pub calls: BoundCalls,
    /// Each function's entry: its lane body where it has one, else its base body.
    pub entries: Box<[usize]>,
    /// Each function's base body.
    pub bases: Box<[usize]>,
    /// Each function's lane body, where it has one.
    pub lanes: Box<[Option<usize>]>,
    /// Each lane helper's address by number, as the system linker bound the helpers the image names
    /// (0 for the rest); `None` for an image placed in process, whose helpers are the process's table.
    pub helpers: Option<&'static [usize]>,
}

/// One function of the image.
pub struct AotFunction {
    pub id: u32,
    /// The base body: every record lowered (a stencil row, or the generic semantic row).
    pub base: BaseImage,
    /// The lane body, where the facts gave it native records; its leaves enter `base`.
    pub lane: Option<LaneImage>,
}

/// The image's call records, by `Symbol::CallRecord` key, with what their bindings keep alive.
pub struct BoundCalls {
    /// The records the direct rows read in place.
    pub records: BoundRecords,
    /// Each record's key by its site, sorted: the VM's call of a site finds its record here.
    pub sites: Box<[((u32, u32, u32), usize)]>,
    pub held: Rc<Held>,
    /// Whether the heap roots `held` (`Heap::hold_folded_roots`), which the first binding asks.
    pub rooted: std::cell::Cell<bool>,
}

/// How the loader finds a heap value the code folded, in the VM that runs the image.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum HeapValueRecipe {
    /// The realm intrinsic numbered `id` (`%Array.prototype%` and the like): `Native::ALL[id]`.
    Intrinsic(u32),
    /// The value of the global binding named by image atom `atom` once the realm is initialized.
    Global(u32),
    /// A string whose text is image atom `atom`: a string constant a lane body loads, allocated
    /// once by the loader (its code roots it), as a frozen image materializes its constant block.
    String(u32),
    /// The `prototype` object of function `function`'s closure in the root activation.
    PrototypeOf(u32),
    /// Function `function`'s closure, where the running program made exactly one: the callee a
    /// construction the closed world proves (`AotFacts::construct_target`) guards by identity.
    ClosureOf(u32),
}

/// How the loader builds a shape the code folded: the prototype it has, the constructor whose
/// construction made the object (`Vm::constructed_root_shape`), and its own fields in insertion
/// order, each by image atom key and attribute bits, interned in the VM's shape tree.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ShapeRecipe {
    /// The `HeapValueRecipe` key of the prototype, or `None` for a null prototype.
    pub prototype: Option<u32>,
    /// The `HeapValueRecipe` key of the closure `new` constructed the object by, or `None` for an
    /// object no construction made.
    pub constructor: Option<u32>,
    pub fields: Box<[(u32, u8)]>,
}

/// A call the closed world proves (`AotFacts::call_target`) that a body makes by its callee's entry:
/// its site, its callee, and the record its direct row reads, as the plan made it. The record's
/// run-time words (the callee's identity, cell, descriptor, captures and global) are a closure's,
/// which the program makes as it runs: the image's record names no callee (`unbound_callee`), so the
/// row refuses every call to the helper until the loader binds the site to the closure it resolved
/// (`BoundCalls::bind`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CallSite {
    pub function: u32,
    pub pc: u32,
    pub callee: u32,
    pub record: quench_bjit::call_record::CallRecord,
}

/// A base body: code, relocations, and where each record starts.
pub struct BaseImage {
    pub code: RelocatableCode,
    /// Byte offset in `code` of record `pc`'s first stencil; `NO_ENTRY` where no control
    /// enters it from outside the body (so no lane leave may target it).
    pub pc_offsets: Box<[u32]>,
    /// The records lowered as the generic semantic row, ascending.
    pub generic: Box<[u32]>,
    /// The registers past the function's own its rows reach (`ImageBody::scratch`).
    pub scratch: u32,
}

/// What the bindings keep: every closure bound, and by key every descriptor the record named.
pub struct Held {
    pub callees: RefCell<FoldedRoots>,
    pub descriptors: Box<[RefCell<Vec<Box<DirectCallee>>>]>,
}

/// A lane body compiled ahead: its code, and what its lowering proved about the entry ABI.
pub struct LaneImage {
    pub code: RelocatableCode,
    /// Whether its back edges poll by fault (`LoweredRegion::fault_poll`): the runner maps the poll page
    /// for it, as for a JIT lane body, and a fault lands at the entry's termination.
    pub fault_poll: bool,
    /// The leaves its lowering laid out (`LoweredRegion::exits`): each place, its missing fact, and the values a leave inside
    /// an inlined frame stores, which the install takes as the body's table, as a JIT lane body keeps its own.
    pub exits: ExitTable,
}

/// Where the records live: in the loader's own allocation (`aot_image::live::install`), or in the
/// executable's writable data, where the system linker placed them beside the code that reads them
/// (`aot_image::object`, `live::linked`).
pub enum BoundRecords {
    Owned(Box<[UnsafeCell<CallRecord>]>),
    Linked(&'static [UnsafeCell<CallRecord>]),
}

/// The text that names the build in a library's bytes, followed by the engine's build ID in 16 hex
/// digits (`quench_runtime_engine`'s `AHEAD_BUILD_ID_MARK`, which names the engine and the core).
pub const AHEAD_BUILD_ID_PREFIX: &[u8; 16] = b"QUENCH_BUILD_ID=";

/// What the system linker placed of an image in this executable (`object::emit`): each function's
/// entry and base body, and the image's file and call records, as its entry table
/// lists them.
#[derive(Clone, Copy)]
pub struct LinkedTable {
    pub entries: &'static [usize],
    pub bases: &'static [usize],
    pub file: &'static [u8],
    pub calls: *mut CallRecord,
    /// The lane helpers the image names, by number (`LiveImage::helpers`).
    pub helpers: &'static [usize],
    /// The native search of each of the image's RegExp literals (`AotImage::regexps`), by index.
    pub regexps: &'static [usize],
}

/// Every body starts on a cache line, which also satisfies each target's function alignment.
pub const CODE_GRANULE: usize = 64;

/// The AOT image the system linker placed in this executable for a program (`aot_image::object`):
/// a VM that runs the program loads it as its ahead images (`Vm::load_linked_image`), and its
/// functions run their bodies on the lane runner (`Vm::install_ahead_body`).
pub enum NativeJsCode {
    /// Code the system linker placed in this executable (`NativeJsProgram::from_linked_image`).
    Placed(LinkedTable),
    /// An image compiled into this process (`NativeJsProgram::compile_eager`): its file, linked
    /// into each VM that attaches it (`aot_image::live::install`).
    Eager(Vec<u8>),
}

pub type NativeProgramResolver =
    dyn Fn(&str, &[&str]) -> Result<Option<NativeJsProgram>, crate::NativeSourceError>;

/// A program bound to native entries compiled for the same host and semantic ABI.
pub struct NativeJsProgram {
    pub program: Rc<ResidualProgram>,
    pub code: Rc<NativeJsCode>,
    pub counts: NativeJsPublicationCounts,
    pub frozen: Option<FrozenAssumptions>,
}

pub type NativeFromLinkedImageHook =
    unsafe fn(ResidualProgram, *const u8) -> Result<NativeJsProgram, String>;
pub type EngineBuildIdHook = fn() -> u64;

crate::vm::layer_hooks::engine_hooks! {
    unsafe fn quench_engine_native_from_linked_image(
        program: ResidualProgram,
        image: *const u8,
    ) -> Result<NativeJsProgram, String>;
}
const _: NativeFromLinkedImageHook = quench_engine_native_from_linked_image;

impl NativeJsProgram {
    /// Adopt a statically linked image table (the engine's `NativeJsProgramOps1::from_linked_image`),
    /// named here so an image's driver, which links the core and its host, reaches it
    /// (`linked_native_sources!`).
    ///
    /// # Safety
    /// `image` must be the aligned entry-table symbol for this exact program, emitted by this
    /// build's object linker; its code, image file and records must live for the process's lifetime.
    #[cfg(feature = "native-execution")]
    pub unsafe fn from_linked_image(
        program: ResidualProgram,
        image: *const u8,
    ) -> Result<Self, String> {
        // SAFETY: the caller's contract is the hook's.
        unsafe { quench_engine_native_from_linked_image(program, image) }
    }
}

/// What a publication lowered, so admission is measured rather than assumed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NativeJsPublicationCounts {
    /// Functions in the program.
    pub functions: usize,
    /// Functions whose entry runs a lane body, leaving to per-PC semantic entries.
    pub bodies_in_lane: usize,
    /// Functions left on the call-threaded body (per-PC semantic entries).
    pub call_threaded: usize,
    /// Instruction sites whose continuation is a folded static transfer.
    pub static_transfers: usize,
    /// Instruction sites that call their opcode's semantic entry.
    pub semantic_entry_sites: usize,
    /// Whole-program globals the image folds, each checked at its read site.
    pub frozen_globals: usize,
    /// Whole-program prototype values the image folds, each guarded at its read site.
    pub frozen_fields: usize,
    /// Functions whose windowed root map would exceed `MAX_MASK_BYTES`: their frames carry
    /// one conservative all-live map.
    pub wide_frame_functions: usize,
}

/// A statically selected semantic helper's C ABI. Operands use `NativeJsOperands`.
#[cfg(feature = "native-execution")]
pub type NativeJsOperationEntry =
    unsafe extern "C" fn(*mut std::ffi::c_void, u64, *const u64, *mut u64) -> i64;

#[cfg(feature = "native-execution")]
pub struct StaticJsOperation {
    pub opcode: Op,
    pub execute: fn(
        &mut Vm,
        &ResidualProgram,
        usize,
        WideInstruction,
        &mut usize,
        bool,
    ) -> Result<StepResult, JsError>,
}

impl AheadImages {
    /// Whether this is the image of `program`, the program numbered `id`; each program is
    /// fingerprinted once.
    #[inline]
    pub fn is_of(&self, id: u32, program: &ResidualProgram) -> bool {
        let mut known = self.known.borrow_mut();
        if let Some((_, of)) = known.iter().find(|(known, _)| *known == id) {
            return *of;
        }
        let of = ahead_program_fingerprint(program) == self.image.fingerprint;
        known.push((id, of));
        of
    }

    /// Whether this is the image the system linker placed at `table`'s entries.
    #[inline]
    pub fn is_linked_at(&self, table: &LinkedTable) -> bool {
        self.placed == Some(table.entries.as_ptr().addr())
    }

    /// Adds `program`'s image while recording; a program that does not lower adds none.
    #[inline]
    pub fn record(program: &ResidualProgram) {
        let Some(lower) = recorded().as_ref().map(|recording| recording.lower) else {
            return;
        };
        Self::keep(program, lower(program));
    }

    /// Adds Wasm program `id`'s image while recording, planned from its module's binding types.
    #[inline]
    pub fn record_wasm(
        vm: &Vm,
        id: ProgramId,
        program: &ResidualProgram,
        bindings: &[crate::WasmBindingType],
    ) {
        let Some(lower) = recorded().as_ref().map(|recording| recording.lower_wasm) else {
            return;
        };
        Self::keep(program, lower(vm, id, program, bindings));
    }

    /// Adds a lowering's image to the recording, or traces why `program` has none.
    fn keep(program: &ResidualProgram, compiled: Result<Self, String>) {
        let images = match compiled {
            Ok(images) => images,
            Err(why) => {
                if crate::trace::Channel::AotLanes.on() {
                    eprintln!("aot-lanes: {} records no image: {why}", program.source_name);
                }
                return;
            }
        };
        if !images.is_empty() {
            if let Some(recording) = recorded().as_mut() {
                recording.images.push(images.image);
            }
        }
    }
}

impl NativeJsProgram {
    /// The canonical metadata used by host job checkpoints and source reporting.
    #[inline]
    pub fn residual(&self) -> &ResidualProgram {
        &self.program
    }
}

impl AheadImages {}

impl AheadImages {
    #[inline]

    pub fn of(image: AotImage) -> Self {
        Self {
            image,
            known: Default::default(),
            linked: None,
            placed: None,
            facts: std::cell::OnceCell::new(),
        }
    }

    /// Whether the image has no functions.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.image.functions.is_empty()
    }
}

impl Clone for NativeJsProgram {
    fn clone(&self) -> Self {
        Self {
            program: self.program.clone(),
            code: self.code.clone(),
            counts: self.counts,
            frozen: self.frozen.clone(),
        }
    }
}

impl RootedCode for Held {
    fn is_published(&self) -> bool {
        true
    }
    fn extend_roots(&self, roots: &mut Vec<crate::Value>) {
        self.callees.borrow().extend_roots(roots)
    }
}
