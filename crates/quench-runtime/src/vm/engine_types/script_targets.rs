//! Script call targets: the per-site target cache, admissions and read memos.

use super::*;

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

/// Entries of the function target memo (`ScriptTargets::by_function`), one per function
/// id modulo the count: a closure first called finds its function's target derived when a
/// closure of the same function was resolved before, as each call of a closure-making
/// function makes a new one. A conflict overwrites the entry, which only costs the next
/// closure of the displaced function a full resolution.
pub const FUNCTION_TARGETS: usize = 64;

/// `LaneStack::noted` entries.
pub const NOTED_SITE_CALLEES: usize = 64;

/// A call site's memo of its read (`MemoRead`). It is live while the site's row is its memo row:
/// every event that makes it stale (a collection, a realm switch, a generation change, a condition
/// that refuses cached calls) retires the table at that event (`retire_read_memos`), which
/// requickens each site back to its full row, so no use checks it.
#[derive(Clone, Copy)]
pub struct ReadMemo {
    /// The call record that made it, whose slot (`CallOperand::memo`) it is.
    pub site: Ip,
    /// The first record of the view `site` belongs to, which a retirement requickens the site through.
    pub view: Ip,
    pub callee: Value,
    pub this_binding: ThisBinding,
    pub read: MemoRead,
}

/// A call record a link installed under a row of its own (`LaneStack::resolved.linked_calls`): the row answers
/// the call from the link's facts until the link's event retires them (`clear_script_targets`), which requickens
/// the record to `unlinked`, the row it had before the link.
#[derive(Clone, Copy)]
pub struct LinkedCall {
    /// The first record of the view the record lies in, which a retirement requickens the record through.
    pub view: Ip,
    pub site: Ip,
    pub unlinked: LaneRow,
}

/// The leaf read form classified for a `ScriptCallTarget`'s returning or forwarding records.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum LeafReadClass {
    None,
    FieldOwn,
    FieldPolymorphic,
    FieldHolder,
    FieldInherited,
    FieldNested,
    FieldPrivate,
    ElementOwn,
    ElementHolder,
    ForwardOwnOwn,
    ForwardOwnHolder,
    ForwardHolderOwn,
    ForwardHolderHolder,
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
    pub this_binding: ThisBinding,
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

/// The size of a `ScriptCallTarget` entry, for a tier that addresses the entries itself.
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
    /// Links into entries, never copies of a closure's view, environment or captures.
    by_function: [u16; FUNCTION_TARGETS],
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
        base: Register,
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
        base: Register,
        field: crate::vm::FieldCache,
    },
    /// That field's array, then its dense element the parameter `index` names.
    Element {
        base: Register,
        field: crate::vm::FieldCache,
        index: u16,
    },
    /// That field's array, then its `length` (`Vm::array_length_field`).
    Length {
        base: Register,
        field: crate::vm::FieldCache,
    },
    /// That field's object, then its own field `second`.
    Nested {
        base: Register,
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
    this_binding: ThisBinding::Sloppy,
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
            by_function: [NO_CALL_LINK; FUNCTION_TARGETS],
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
    /// publishing a body sets it again on every entry of the view (`LaneStack::retire_view_targets`).
    /// The lane's admission never carries it, so the proved call's one admission compare
    /// (`script_call_prove_miss`) also tests the proof; every other test of an entry ignores it
    /// (`Admission::admits`).
    pub const UNPROVEN: u64 = 1 << 61;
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
    /// A function link names a reusable closure. Program and generation belong to
    /// the admission check in the caller.
    #[inline]
    pub fn for_function(&self, function: u32) -> Option<&ScriptCallTarget> {
        let link = self.by_function[function_slot(function)];
        self.entries
            .get(usize::from(link))
            .filter(|entry| entry.function == function)
    }

    /// Maintain the secondary index as a set rotates. A newer closure at another
    /// set may have claimed either link already.
    #[inline]
    pub fn displace(&mut self, set: usize) {
        let second = set | 1;
        let evicted = &mut self.by_function[function_slot(self.entries[second].function)];
        if usize::from(*evicted) == second {
            *evicted = NO_CALL_LINK;
        }
        let moved = &mut self.by_function[function_slot(self.entries[set].function)];
        if usize::from(*moved) == set {
            *moved = second as u16;
        }
        self.entries[second] = self.entries[set];
    }

    /// Numeric bodies specialize to the individual closure. Only a plain body
    /// supplies an entry whose closure fields the next caller can rebind.
    #[inline]
    pub fn record(&mut self, set: usize, target: ScriptCallTarget, numeric: bool) {
        let link = &mut self.by_function[function_slot(target.function)];
        if !numeric {
            *link = set as u16;
        } else if usize::from(*link) == set {
            // A heap index reused after collection may replace the first way in place.
            *link = NO_CALL_LINK;
        }
        self.entries[set] = target;
    }

    #[inline]
    pub fn clear(&mut self) {
        self.entries.fill(EMPTY_SCRIPT_CALL_TARGET);
        self.by_function.fill(NO_CALL_LINK);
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
    pub const CONDITIONS: u64 = Self::REFUSED | Self::NO_SCRIPT_HOST;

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
    /// (the lane's script-host condition, `LaneStack::set_script_host_condition`): every cached call misses, so
    /// the plain call's handler need not test the flag.
    pub const NO_SCRIPT_HOST: u64 = 1 << 62;

    /// The condition word of a lane run that calls script functions (`allowed`) or none
    /// (`Admission::NO_SCRIPT_HOST`), as `LaneStack::set_script_host_condition` takes it.
    #[inline(always)]
    pub const fn script_host_condition(allowed: bool) -> u64 {
        if allowed { 0 } else { Self::NO_SCRIPT_HOST }
    }
}

impl std::ops::Index<usize> for ScriptTargets {
    type Output = ScriptCallTarget;
    #[inline]
    fn index(&self, index: usize) -> &ScriptCallTarget {
        &self.entries[index]
    }
}

/// `Side::native` of a side that names no native frame.
pub const NO_NATIVE: usize = usize::MAX;

#[inline]
fn function_slot(function: u32) -> usize {
    const { assert!(FUNCTION_TARGETS.is_power_of_two()) };
    function as usize & (FUNCTION_TARGETS - 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn function_links_follow_the_view_through_rotation_and_eviction() {
        let mut targets = ScriptTargets::with_len(SCRIPT_CALL_TARGETS_INITIAL);
        let mut target = EMPTY_SCRIPT_CALL_TARGET;
        target.function = 7;
        targets.record(0, target, false);
        targets.entries[0].registers = 12;
        assert_eq!(targets.for_function(7).unwrap().registers, 12);
        targets.displace(0);
        target.function = 8;
        targets.record(0, target, false);
        assert_eq!(targets.for_function(7).unwrap().registers, 12);
        targets.displace(0);
        assert!(targets.for_function(7).is_none());
        targets.clear();
        assert!(targets.for_function(8).is_none());
    }

    #[test]
    fn moving_an_older_closure_preserves_a_newer_link_and_numeric_reuse_retires_it() {
        let mut targets = ScriptTargets::with_len(SCRIPT_CALL_TARGETS_INITIAL);
        let mut target = EMPTY_SCRIPT_CALL_TARGET;
        targets.record(0, target, false);
        target.registers = 9;
        targets.record(2, target, false);
        targets.displace(0);
        assert_eq!(targets.for_function(0).unwrap().registers, 9);
        assert!(targets.for_function(FUNCTION_TARGETS as u32).is_none());
        targets.record(2, target, true);
        assert!(targets.for_function(0).is_none());
    }
}
