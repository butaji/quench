//! Script call targets: the per-site target cache, admissions and read memos.

use super::*;

/// The per-VM storage of the callee admission cache.
#[derive(Default)]
pub struct CalleeAdmissions {
    /// The cache, made by its first admission (`cache_mut`): a VM that runs no native body keeps
    /// none, and one that does commits only the pages its admissions reach (`zeroed_boxed_slice`).
    pub cache: std::sync::OnceLock<Box<[FramelessCallEntry]>>,
    /// Each function's last admission, by function index, with its program and closure
    /// environment: a fresh closure of it shares all but its callee and captures (`admit`).
    pub functions: Vec<(u32, Value, FramelessCallEntry)>,
}

/// A compiled body a frameless activation runs directly (`Vm::direct_tier_entry`): the
/// artifact, held weakly so that the tier retiring it ends the direct run,
/// and the `Return` its result completes. The artifact owns the input signature.
pub struct DirectTierEntry {
    pub compiled: std::rc::Weak<CompiledJsFunction>,
    pub return_pc: usize,
    pub return_register: crate::bytecode::Register,
    /// The function the entry runs, whose entries the diagnostics report counts.
    pub function: (ProgramId, u32),
    pub params: u16,
}

/// The store sites a general store has called a setter at, one bit each by the site's cache
/// index modulo the set's width: the lane looks for a setter only at such a site, so a store
/// that meets none pays no lookup. Sites sharing a bit only make that lookup.
/// The set is the lane stack's own (`LaneStack::setter_sites`): a plain load per store, no
/// thread-local access or borrow.
pub const SETTER_SITE_BITS: usize = 1 << 16;

/// Per call site, the targets resolved there, ordered by function index.
pub struct SiteHits(pub RefCell<Vec<Vec<TargetHits>>>);

/// The callee word each in-place native row admits (`staged::guard::same_word`), one
/// slot per row: the function the lane proved, from its record, to be the row's native, `UNPROVEN`
/// before. The proof is a dependency of the lane's generation: a new one (a collection, which may
/// free a function and reuse its id, or another realm: `LaneStack::enter_generation`) forgets
/// every identity, as it retires the script targets, and the next call proves it again.
pub struct NativeIdentities(pub [u64; IDENTITY_SLOTS]);

/// Plans `shared_window_plan` keeps, one slot per function index modulo this.
pub const SHARED_PLANS: usize = 8;

/// The script target a call site links, as the unit inlines it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CallTarget {
    pub callee: CalleeBinding,
    pub function: u32,
}

/// Entries of the function target memo (`LaneStack::resolved.function_targets`), one per function
/// id modulo the count: a closure first called finds its function's target derived when a
/// closure of the same function was resolved before, as each call of a closure-making
/// function makes a new one. A conflict overwrites the entry, which only costs the next
/// closure of the displaced function a full resolution.
pub const FUNCTION_TARGETS: usize = 64;

/// `LaneStack::noted` entries.
pub const NOTED_SITE_CALLEES: usize = 64;

/// A call site's memo of its read (`MemoRead`), valid for `callee` in the generation and
/// program it was made in, as `ScriptCallTarget` is.
#[derive(Clone, Copy)]
pub struct ReadMemo {
    /// The call record that made it, whose slot (`CallOperand::memo`) it is.
    pub site: Ip,
    pub callee: Value,
    pub admission: Admission,
    pub this_binding: ThisBinding,
    pub read: MemoRead,
}

/// The leaf read form classified for a `ScriptCallTarget`'s returning or forwarding records.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum LeafReadClass {
    None = 0,
    FieldOwn = 1,
    FieldPolymorphic = 2,
    FieldHolder = 3,
    FieldInherited = 4,
    FieldNested = 5,
    FieldPrivate = 6,
    ElementOwn = 7,
    ElementHolder = 8,
    ForwardOwnOwn = 9,
    ForwardOwnHolder = 10,
    ForwardHolderOwn = 11,
    ForwardHolderHolder = 12,
}

const THIS_BINDING_MASK: u8 = 0b11;
const LEAF_CLASS_SHIFT: u8 = 2;
const LEAF_CLASS_MASK: u8 = 0x0f;
const THIS_BINDINGS: [ThisBinding; 4] = [
    ThisBinding::Sloppy,
    ThisBinding::Strict,
    ThisBinding::Lexical,
    ThisBinding::CallerReceiver,
];
const LEAF_READ_CLASSES: [LeafReadClass; 16] = [
    LeafReadClass::None,
    LeafReadClass::FieldOwn,
    LeafReadClass::FieldPolymorphic,
    LeafReadClass::FieldHolder,
    LeafReadClass::FieldInherited,
    LeafReadClass::FieldNested,
    LeafReadClass::FieldPrivate,
    LeafReadClass::ElementOwn,
    LeafReadClass::ElementHolder,
    LeafReadClass::ForwardOwnOwn,
    LeafReadClass::ForwardOwnHolder,
    LeafReadClass::ForwardHolderOwn,
    LeafReadClass::ForwardHolderHolder,
    LeafReadClass::None,
    LeafReadClass::None,
    LeafReadClass::None,
];
const _: () = assert!(ThisBinding::CallerReceiver as u8 <= THIS_BINDING_MASK);
const _: () = assert!(LeafReadClass::ForwardHolderHolder as u8 <= LEAF_CLASS_MASK);

/// Packed `ThisBinding` (bits 0..2) and `LeafReadClass` (bits 2..6) in one byte so
/// `ScriptCallTarget` stays 64 bytes exact.
#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(transparent)]
pub struct TargetBinding(pub u8);

impl TargetBinding {
    #[inline]
    pub const fn new(this_binding: ThisBinding, leaf: LeafReadClass) -> Self {
        Self((this_binding as u8) | ((leaf as u8) << LEAF_CLASS_SHIFT))
    }

    #[inline]
    pub const fn this_binding(self) -> ThisBinding {
        THIS_BINDINGS[(self.0 & THIS_BINDING_MASK) as usize]
    }

    #[inline]
    pub const fn leaf_class(self) -> LeafReadClass {
        LEAF_READ_CLASSES[((self.0 >> LEAF_CLASS_SHIFT) & LEAF_CLASS_MASK) as usize]
    }

    #[inline]
    pub const fn with_this_binding(self, this_binding: ThisBinding) -> Self {
        Self((self.0 & !THIS_BINDING_MASK) | (this_binding as u8))
    }

    #[inline]
    pub const fn with_leaf_class(self, leaf: LeafReadClass) -> Self {
        Self((self.0 & !(LEAF_CLASS_MASK << LEAF_CLASS_SHIFT)) | ((leaf as u8) << LEAF_CLASS_SHIFT))
    }
}

/// A user function a lane `Call` may activate without a frame, valid as the general loop's
/// `InLoopCallTarget` is: for `callee` while the collection epoch and realm it was resolved
/// under hold, which its `generation` names. A target serves calls from `program`, the
/// callee's own, or, held apart (`LaneStack::resolved.cross_targets`), from any other program, whose
/// calls it only activates, switching the lane to its program (`enter_program_in_lane`).
#[derive(Clone, Copy)]
pub struct ScriptCallTarget {
    pub callee: Value,
    /// The generation it was resolved in and the program it serves (`Admission`).
    pub admission: Admission,
    pub function: u32,
    pub env: Value,
    pub view: *const LaneView,
    pub registers: u16,
    /// The lane-stack room its plain activation reserves (`fill_room::<SCRIPT_FILL_BLOCK>` of
    /// `registers`), derived once.
    pub room: u16,
    pub params: u16,
    /// Packed `ThisBinding` and classified `LeafReadClass`.
    pub binding: TargetBinding,
    /// The `this` a plain call (an `undefined` receiver) binds: an arrow's own
    /// (`ThisBinding::Lexical`), found in its environment when it was resolved, the realm's
    /// global object for a sloppy function, `undefined` for any other binding. A plain call
    /// reads it in one load (`plain_call_activation`).
    pub lexical_this: Value,
    /// `TARGET_CONSTRUCTS` where `new` may activate it too (`Vm::inline_constructible`), and
    /// `TARGET_INITIALIZES` where `new` may run its body as the stores alone
    /// (`Function::only_initializes_this_fields`).
    pub forms: u8,
    /// The registers its plain activation starts `undefined` (`ResidualProgram::entry_fill`),
    /// at most `u8::MAX`: past one `WINDOW_FILL_BLOCK` it starts every register so.
    pub fill: u8,
    /// How a plain call enters it.
    pub entry: CallEntry,
    /// The dense storage header its depth-0 captures read (`LaneContext::capture`), or null where the walk
    /// does not end at a function environment or its storage is sparse. The storage of a live environment never
    /// moves, and the generation retires the target at the next collection.
    pub capture: *const usize,
    /// The `LaneStack::forwarded_methods` index of a constructor body forwarding to a method
    /// of `this` (`Function::forwarded_this_method`), which a construction may activate
    /// directly, or `NO_FORWARDED_METHOD`. An index, not the record, keeps every target's
    /// cache entry its size.
    pub forwarded_method: u16,
}

/// Where the call row's one guard (`staged::call::guard_bound_target`) reads a `ScriptCallTarget`: its
/// callee word and its admission word, and the entry's size, for a tier that addresses the entries itself.
pub const SCRIPT_TARGET_CALLEE_OFFSET: usize = core::mem::offset_of!(ScriptCallTarget, callee);

pub const SCRIPT_TARGET_ADMISSION_OFFSET: usize =
    core::mem::offset_of!(ScriptCallTarget, admission);

pub const SCRIPT_TARGET_BYTES: usize = core::mem::size_of::<ScriptCallTarget>();
const _: () = assert!(SCRIPT_TARGET_BYTES == 64);

/// A lane run's generation (`LaneStack::generation`), narrow so a cache entry stays one
/// line; its wrap clears every entry, so no stale one can match a reused number.
pub type ScriptGeneration = u32;

/// A script call cache (`LaneStack::resolved.script_targets`, `cross_targets`): sets of
/// `SCRIPT_TARGET_WAYS` entries, growing from `SCRIPT_CALL_TARGETS_INITIAL` entries.
/// Entry pointers (`Vm::script_call_entry`) are not held across a resolution, which is
/// where it grows.
pub struct ScriptTargets {
    pub entries: Box<[ScriptCallTarget]>,
    /// Live targets displaced from their set since it last grew.
    pub displaced: usize,
    /// The hash shift of its sets (`shape_memo::direct_mapped_shift`), derived with its size.
    pub set_shift: u32,
}

/// What a function's body fixes about a frameless call target of it
/// (`Vm::frameless_call_target`): its entry apart from a kept `arguments`, and whether `new`
/// may activate it or run it as its stores alone.
#[derive(Clone, Copy)]
pub struct TargetBody {
    pub entry: CallEntry,
    pub constructs: bool,
    pub initializes: bool,
    /// Whether an `Activates` body runs as a leaf (`leaf_body`), and what its records then read
    /// of the context: only where the tier could not claim it at the first resolution, which
    /// specialized its returns for good.
    pub leaf: Option<LeafForm>,
}

/// A generation and a program in one word, so admitting a cached target or memo against the
/// running lane (`LaneStack::admission`) is one compare.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Admission(pub u64);

/// What a call site's read target answered with (`script_call_memo_miss`), so the site's
/// next call of the same callee makes the hits alone: the target's read, or a forwarding
/// body's field and method reads and the read of the method they found. Every part depends
/// on the callee alone, whose body is fixed, and on the shapes its steps name.
#[derive(Clone, Copy)]
pub enum MemoRead {
    Leaf(MemoLeaf),
    Forward {
        /// The forwarding body's field read: the object `base` names, then its method.
        base: u16,
        field: crate::vm::FieldCache,
        method_field: crate::vm::FieldCache,
        /// The forwarding body's parameters, which it passes on in order.
        params: u16,
        /// The method the reads found, a `CallEntry::reads` target, whose `this` is not lexical.
        method: Value,
        read: MemoLeaf,
    },
}

/// A target function and how often the callout resolved it at a site.
#[derive(Clone, Copy)]
pub struct TargetHits {
    pub function: u32,
    pub hits: u64,
}

/// A read a call site's memo makes (`MemoRead`): its field steps as copies of the field
/// cache entries that answered them (`Vm::record_field_entry_hit`), so a step is one shape
/// test. A read of a polymorphic or inherited entry, which probes further, has no memo.
#[derive(Clone, Copy)]
pub enum MemoLeaf {
    /// The field of the object `base` names (`read_base_in_lane`).
    Field {
        base: u16,
        field: crate::vm::FieldCache,
    },
    /// That field's array, then its dense element the parameter `index` names.
    Element {
        base: u16,
        field: crate::vm::FieldCache,
        index: u16,
    },
    /// That field's array, then its `length` (`Vm::array_length_field`).
    Length {
        base: u16,
        field: crate::vm::FieldCache,
    },
    /// That field's object, then its own field `second`.
    Nested {
        base: u16,
        field: crate::vm::FieldCache,
        second: crate::vm::FieldCache,
    },
}

pub const EMPTY_SCRIPT_CALL_TARGET: ScriptCallTarget = ScriptCallTarget {
    callee: Value::UNDEFINED,
    // Never proved, so no proved call's compare can match it (`Admission::UNPROVEN`).
    admission: Admission(
        Admission::new(NO_SCRIPT_GENERATION, ProgramId::MAIN).0 | Admission::UNPROVEN,
    ),
    function: 0,
    env: Value::UNDEFINED,
    view: std::ptr::null(),
    registers: 0,
    room: 0,
    params: 0,
    binding: TargetBinding::new(ThisBinding::Sloppy, LeafReadClass::None),
    lexical_this: Value::UNDEFINED,
    forms: 0,
    fill: 0,
    entry: CallEntry::Activates,
    capture: std::ptr::null(),
    forwarded_method: NO_FORWARDED_METHOD,
};

/// A generation no lane runs under: an empty target entry never matches.
pub const NO_SCRIPT_GENERATION: ScriptGeneration = 0;

/// Entries a script call cache starts with: a program that calls few distinct callees keeps
/// 16 KiB per table resident instead of 64 (V8-v7 max RSS, both tables: about 100 KiB per
/// fixture). A cache grows to `SCRIPT_CALL_TARGETS` by this factor each time it has
/// displaced more live targets than it holds.
pub const SCRIPT_CALL_TARGETS_INITIAL: usize = 16;

impl NativeIdentities {
    pub const fn new() -> Self {
        Self([UNPROVEN; IDENTITY_SLOTS])
    }
}

impl Default for NativeIdentities {
    fn default() -> Self {
        Self::new()
    }
}

impl ScriptTargets {
    pub fn with_len(len: usize) -> Self {
        Self {
            entries: vec![EMPTY_SCRIPT_CALL_TARGET; len].into_boxed_slice(),
            displaced: 0,
            set_shift: crate::vm::shape_memo::direct_mapped_shift(len / SCRIPT_TARGET_WAYS),
        }
    }
}

/// A `LaneInstruction::call_link` that names no entry: no cache holds this many.
pub const NO_CALL_LINK: u16 = u16::MAX;

/// Entries per set: the one most recently resolved first, then the one before it, so two
/// callees whose indices share a set both stay resolved.
pub const SCRIPT_TARGET_WAYS: usize = 2;

/// A slot no callee matches: the direct function word of an id no record has (record ids lie
/// below the record space's capacity, 2^24).
pub const UNPROVEN: u64 = crate::value::ValueLayout::DIRECT_FUNCTION_TAG | u32::MAX as u64;

impl Admission {
    #[inline(always)]
    pub const fn new(generation: ScriptGeneration, program: ProgramId) -> Self {
        debug_assert!(
            program.raw() as u64 <= Self::PROGRAM_MASK,
            "a program id below the flag bits"
        );
        Self(generation as u64 | (program.raw() as u64) << Self::PROGRAM_SHIFT)
    }
    /// A bit a script call cache entry's admission carries until a plain call's link proves it
    /// (`script_call_prove_miss`, link-proofs.md), or a leaf call's link proves a leaf entry
    /// (`script_call_leaf_prove_miss`, leaf-keeping-c.md): its entry activates as its
    /// registers alone (`CallEntry::activates`), the leaf call form's entry checked too, and its
    /// cell body unpublished. Every entry is remembered with it (`ScriptTargets::remember`), and
    /// publishing a body sets it again on every entry of the view (`Vm::unprove_view_entries`).
    /// The lane's admission never carries it, so the proved call's one admission compare
    /// (`script_call_prove_miss`) also tests the proof; every other test of an entry ignores it
    /// (`Admission::admits`).
    pub const UNPROVEN: u64 = 1 << 61;
}

impl CalleeAdmissions {
    /// Forgets every admission (`Vm::clear_call_targets`).
    #[inline]
    pub fn clear(&mut self) {
        if let Some(cache) = self.cache.get_mut() {
            cache.fill(FramelessCallEntry::default());
        }
        self.functions.clear();
    }
}

impl Admission {
    /// Where the program sits in the word: above the generation.
    pub const PROGRAM_SHIFT: u32 = ScriptGeneration::BITS;

    /// A bit no target's or memo's admission has: the lane's carries it while a condition
    /// no cached call may run under holds (`LaneStack::refuse_cached_calls`), so every
    /// admission fails, and the paths that resolve again decide.
    pub const REFUSED: u64 = 1 << 63;
    /// The program's bits above `PROGRAM_SHIFT`, below the flag bits.
    pub const PROGRAM_MASK: u64 =
        (1 << (Self::DIAGNOSED.trailing_zeros() - Self::PROGRAM_SHIFT)) - 1;
}

impl CallTarget {
    #[inline]
    pub fn identity(self) -> Option<Value> {
        match self.callee {
            CalleeBinding::Identity(value) | CalleeBinding::Forwarded { callee: value, .. } => {
                Some(value)
            }
            _ => None,
        }
    }
}

impl ScriptTargets {
    #[inline]
    pub fn clear(&mut self) {
        self.entries.fill(EMPTY_SCRIPT_CALL_TARGET);
        self.displaced = 0;
    }
}

impl Admission {
    /// A bit the lane's admission carries while the tier's diagnostics count every entry
    /// (`LaneStack::set_diagnosed`), which a proved call does not: no entry proved before they
    /// were enabled admits a proved call, and none is proved while they are. Unlike the
    /// conditions, targets and memos made under them carry it too (`current_admission`), so
    /// the unproved paths still hit.
    pub const DIAGNOSED: u64 = 1 << 60;
    /// The bits the lane's admission takes from `LaneStack::refused`.
    pub const LANE_BITS: u64 = Self::CONDITIONS | Self::DIAGNOSED;
}

impl Admission {
    /// Every bit only the lane's admission carries.
    pub const CONDITIONS: u64 = Self::REFUSED | Self::NO_SCRIPT_CALLS;

    #[inline(always)]
    pub const fn program(self) -> ProgramId {
        ProgramId::from_raw(((self.0 >> Self::PROGRAM_SHIFT) & Self::PROGRAM_MASK) as u32)
    }
}

impl NativeIdentities {
    #[inline]
    pub fn forget(&mut self) {
        self.0 = [UNPROVEN; IDENTITY_SLOTS];
    }
}

impl Admission {
    /// A bit the lane's admission carries while its run calls no script functions
    /// (`LaneContext::script_calls`, `LaneStack::set_script_calls`): every cached call misses, so
    /// the plain call's handler need not test the flag.
    pub const NO_SCRIPT_CALLS: u64 = 1 << 62;
}

impl std::ops::Index<usize> for ScriptTargets {
    type Output = ScriptCallTarget;
    #[inline(always)]
    fn index(&self, index: usize) -> &ScriptCallTarget {
        &self.entries[index]
    }
}

/// `Side::native` of a side that names no native frame.
pub const NO_NATIVE: usize = usize::MAX;
