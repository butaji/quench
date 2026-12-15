//! Construct plans: how a constructor's object is laid out, its fields and inherited constants.

use super::*;
use quench_rows::specialization::{SiteFact, Specialization};
use quench_edge::ShapeId;

/// The identity slots of the in-place native rows: one per builtin row, then one per Math row,
/// then one per lean row.
/// An upper bound the engine checks (`native_calls`): the builtin, Math and lean rows it derives.
pub const IDENTITY_SLOTS: usize = 225;

/// A forwarding constructor whose activation a construction skipped
/// (`forwarded_construction_in_lane`): what its frame holds when activations become frames,
/// pending at its forwarding call.
#[derive(Clone, Copy)]
pub struct SkippedForwarder {
    pub function: u32,
    pub callee: Value,
    pub env: Value,
    pub method: crate::bytecode::ForwardedThisMethod,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum FieldReceiver {
    This,
    /// A register the region never writes.
    Register(Register),
    /// The value of the region's field at this index (`LoopRegion::fields`), an earlier one.
    Field(usize),
    /// The value of this depth-0 capture slot, which no region stores (`receivers::captured`).
    Capture(u16),
}

/// Entries of the construct plan cache, indexed by the callee's heap index.
pub const CONSTRUCT_PLANS: usize = 64;

/// What a constructor's initializer body (`ScriptCallTarget::initializes`) made of a receiver
/// whose adds all hit: the callee's receiver template under `prototype`, which the callee and
/// that prototype alone determine, ends at `shape`, its fields the arguments for
/// `parameters[..fields]` in order, a defaulted one's fallback in place of a falsy argument.
/// While the plan's dependency holds (`watch_construct_plan`: the values and layouts of the
/// objects it read and of the chains above them), those adds would hit again with the same
/// transitions, so the object can be allocated finished.
#[derive(Clone, Copy)]
pub struct ConstructPlan {
    pub callee: Value,
    /// The callee's own layout that fixes where its `prototype` lives
    /// (`Vm::function_prototype_layout`), which a construct reads it through.
    pub callee_layout: (ShapeId, usize),
    pub prototype: Value,
    pub shape: ShapeId,
    /// The receiver's header (`ConstructPlan::derive_header`): of inline storage when its
    /// fields fit the inline slots, else of an arena run.
    pub header: InlineObjectHeader,
    pub kind: ConstructPlanKind,
    pub fields: u8,
    pub parameters: [u16; CONSTRUCT_PLAN_FIELDS],
    /// Fields whose store defaults a falsy argument (`InitializerStore::fallback`), one bit
    /// per field index, each taking `fallbacks` at its index then.
    pub defaulted: PlanFieldMask,
    /// Fields whose store writes a constant (`InitializerValue::Constant`), one bit per field
    /// index, each taking `fallbacks` at its index whatever is passed.
    pub constant: PlanFieldMask,
    /// Fields whose store computes a Number from its parameter (`InitializerValue::Numeric`),
    /// one bit per field index, each with `operators` and the constant in `fallbacks` at it.
    pub computed: PlanFieldMask,
    /// Each field's class, derived from the masks with the header (`derive_header`), so a
    /// construction walks one dense array.
    pub classes: [FieldClass; CONSTRUCT_PLAN_FIELDS],
    pub operators: [u8; CONSTRUCT_PLAN_FIELDS],
    pub fallbacks: [Value; CONSTRUCT_PLAN_FIELDS],
    /// For a forwarding constructor's plan, where its body's reads resolved
    /// (`forwarded_construction_in_lane`), which the plan's own proof keeps. Its fields, if any, are
    /// those its forwarded initializer stores (`record_forwarded_fields_in_lane`).
    pub forwarded: Option<ForwardedResolution>,
    /// The field a nested construction gives a fresh object each time (`NestedField`).
    pub nested: Option<NestedField>,
    /// For a class whose constructor only constructs its parent (`super_construction`),
    /// the parent whose stores the plan holds; `undefined` for any other plan. The plan holds
    /// while the class's [[Prototype]] is still that parent, which `super(...)` constructs.
    pub super_parent: Value,
}

/// What a `GetField` reads: named fields one after another from a root receiver (`this` or
/// a register), each step with the cache site that answers it.
#[derive(Clone, Debug)]
pub struct FieldPath {
    pub root: FieldReceiver,
    pub steps: Vec<(crate::bytecode::Atom, u16)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FieldUse {
    pub receiver: FieldReceiver,
    pub atom: crate::bytecode::Atom,
    pub cache_site: u16,
    pub tagged: bool,
}

/// One bit per field a `ConstructPlan` names (`defaulted`, `constant`, `computed`). Thirty-two
/// covers the constructors of real packages (semver's `SemVer` stores ten fields): a constructor
/// past the plan builds a plan attempt and moves its storage on every construction, about 13x
/// the planned cost.
pub type PlanFieldMask = u32;

/// Fields a `ConstructPlan` names, one per mask bit; an initializer storing more keeps running its adds.
pub const CONSTRUCT_PLAN_FIELDS: usize = PlanFieldMask::BITS as usize;

/// Which constructions allocate from a `ConstructPlan`, and how they compute its fields.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ConstructPlanKind {
    /// An initializer constructor's plan (`initialize_fields_in_lane`) whose fields are the
    /// arguments as passed.
    Passed,
    /// An initializer constructor's plan with defaulted or computed fields
    /// (`ConstructPlan::defaulted`, `ConstructPlan::computed`).
    Defaulted,
    /// A forwarding constructor's plan (`planned_receiver_in_lane`), which holds only with its
    /// forwarding (`forwarded_fields_in_lane`).
    Forwarding,
}

/// Where a forwarding constructor's reads of `this.<method>` and its `apply` resolved under
/// a construct plan (`ConstructPlan::forwarded`). The plan's dependency covers the plan's
/// prototype (the method's slot value), the method (its shape and prototype, which could
/// shadow `apply`) and the holder of `apply`, so while the plan holds `method` is what the
/// forwarding reads and `apply` is the intrinsic: a use reads them from here.
#[derive(Clone, Copy)]
pub struct ForwardedResolution {
    pub method: Value,
    pub apply_holder: Value,
    /// The forwarded method's function whose initializer stores the plan's fields record
    /// (`record_forwarded_fields_in_lane`), when it has fields: the method this resolution
    /// reads must still be of it.
    pub initializer: Option<(ProgramId, u32)>,
}

/// A field of a plan that takes a fresh object of `constructor`, constructed from the
/// constants `arguments` by its own plan (`InitializerValue::Construct`). The plan's
/// dependency covers the objects the constructor was read through (`held`, the first `depth`),
/// so the constructor holds while the plan does.
#[derive(Clone, Copy)]
pub struct NestedField {
    pub field: u8,
    pub constructor: Value,
    pub arguments: [Value; NESTED_ARGUMENTS],
    /// Where its chain starts: the capture (a `LoadCapture` immediate) of the initializer's
    /// closure environment `env`, holding `root` (`nested_root_holds`).
    pub env: Value,
    pub capture: u32,
    pub root: Value,
    pub held: [Value; NESTED_CHAIN],
    pub depth: u8,
    /// Whether the field takes a fresh object of `constructor`; else it takes `constructor`
    /// itself, the value its chain read (`NestedConstruct::constructs`), which the plan keeps
    /// as the field's constant.
    pub constructs: bool,
}

/// A `GetField` record's operand: its immediate, and the exact receiver shape its own-field
/// hint names, `NO_FIELD_RECEIVER` for none. The hint's slot is the record's `call_link`,
/// which no field record reads otherwise (`holds_no_call_link`). An inherited read's record
/// hints the inherited entry that last answered it instead (`set_inherited_hint`): its shape
/// is then `INHERITED_HINT` and its `call_link` that entry's index; a polymorphic read's, the
/// prototype-held read that last answered it (`set_holder_hint`), `HOLDER_HINT` and its index.
#[derive(Clone, Copy)]
#[repr(C)]
pub struct FieldOperand {
    pub imm: u32,
    pub shape: ShapeId,
}

/// The cache tier a single-read `GetField` site's entries call for, to which a miss of its
/// single-entry handler moves the record (`row_get_field_miss`, `row_returning_field_miss`).
/// The discriminant indexes the engine's per-tier row table (`TIER_ROWS`), so it is pinned.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FieldSiteTier {
    /// A nested read whose steps hit primary own entries, or an array's own `length`
    /// (`nested_value_in_lane`).
    Nested = 0,
    /// A nested read with another step, which only the general cached read makes.
    General = 1,
    /// A read that met an accessor the site cached (`Vm::field_site_getter`).
    Getter = 2,
    /// Past one shape (`Vm::field_site_polymorphic`).
    Polymorphic = 3,
    /// A primary entry naming a prototype holder (`Vm::field_site_holder`).
    Holder = 4,
    /// An entry beyond the immediate prototype (`Vm::field_site_inherited`).
    Inherited = 5,
    /// The primary own entry, which the record already reads.
    Own = 6,
}

/// An own member a constant-marked object holds (`Vm::own_constant_of`): the object a lane body
/// guards by identity, the exact shape it depends on (whose write retires the body), and the
/// value the member holds while the object is marked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OwnConstant {
    pub object: Value,
    pub shape: ShapeId,
    pub value: Value,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NativeFieldLoad {
    /// The receiver shape the site's cache proved, as the cache site's specialization (`SiteFact::Shape`), resting on
    /// that shape (`Dep::shape`).
    pub specialization: Specialization,
    /// The field cache site the load reads, by its owner (`Vm::field_cache_index`): a step of its shape set retires the
    /// code enrolled on it (`code_dependencies::subscribe_field_cache`).
    pub cache: u32,
    /// The exact shape of the receiver's prototype, an object record, that holds the slot;
    /// `None` for the receiver's own (`FieldCache::holder`).
    pub holder: Option<u32>,
    pub slot: u16,
    pub storage_len: usize,
    pub storage: Option<PlainPropertyStorage>,
    /// The slot's type when the plan was made (`Heap::slot_type`), which every store maintains:
    /// an online body subscribes to it (`LaneDependencies`) and reads the slot at it with no tag
    /// test; code that does not subscribe tests the tag and leaves where it fails.
    pub ty: crate::typed_ir::Type,
    /// For an own read of a direct-object slot, the layout id every object the slot held had when
    /// the plan was made (`Heap::slot_layout`): a read of it proves the loaded object's whole
    /// header, while its `SlotDependency` holds.
    pub slot_layout: Option<crate::typed_ir::LayoutSet>,
    /// For a holder read, the value its proved holder holds when the code was compiled
    /// (`Vm::inherited_constant`), with the chain from the receiver's prototype it was read
    /// through: a Stable fact. A read takes it while the receiver's prototype is that one; a
    /// change of the value retires the code that took it (`heap::subscribe_prototype_values`), as
    /// does a layout change of a prototype on its chain (`Heap::subscribe_prototype_chain`).
    pub inherited: Option<InheritedConstant>,
    /// Whether a live function record had the receiver shape when the plan was made: a read
    /// then proves a readable record (an object or a function's), never a direct object.
    pub function_shape: bool,
    /// For an own read, the layout id (`Object::hint_layout`) of the receivers the site's lane
    /// record last answered: the read guards it in one compare of the record's own word,
    /// proving the shape and the storage form, and reads that form's layout, a fact of the id,
    /// with no test (`IcOp::GuardLayout`).
    pub formed: Option<u32>,
    /// For a holder read, the layout id of the holder (`FieldCache::holder_id`) where the entry
    /// kept one: a guard of it proves the holder's whole header, which names `holder` as its
    /// shape, so it replaces the holder's shape guard (`IcOp::GuardLayout`, `field_plans`).
    pub holder_id: Option<u32>,
    /// For a holder read, whether the proved chain holds no member of the name: the read answers
    /// `undefined` (its `inherited` value) and `slot` names nothing to load.
    pub absent: bool,
}

impl NativeFieldLoad {
    /// The receiver shape the load reads: the payload of its `SiteFact::Shape`; `None` for any other fact.
    pub fn shape(&self) -> Option<ShapeId> {
        match self.specialization.fact() {
            SiteFact::Shape(shape) => Some(shape),
            SiteFact::Operands(_) | SiteFact::Target(_) | SiteFact::Range { .. } | SiteFact::Form(_) | SiteFact::IntKinds(_) | SiteFact::Decoded => None,
        }
    }
}

/// An inherited read's values, each fixed by the receiver's prototype link that names its
/// holder, as they were when the code was compiled, and the prototypes from that link to the
/// holder each was read through (`PrototypeChain::depth`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InheritedConstant {
    pub values: [(u32, Value); INHERITED_PROTOTYPES],
    pub depths: [u8; INHERITED_PROTOTYPES],
    pub count: u8,
}

/// The whole-program assumptions an eager image folded, replayed when it loads.
pub struct FrozenAssumptions {
    pub invalidation: crate::code_dependencies::Invalidation,
    /// Whole-program globals the code folds (its read-site guards verify them).
    pub globals: Box<[crate::bytecode::Atom]>,
    /// Whole-program prototype values the code folds.
    pub fields: Box<[crate::bytecode::Atom]>,
    /// Set when any assumption no longer holds; the code leaves at its invalidation point.
    pub watch: Rc<crate::code_dependencies::PublishedCode<()>>,
    /// The program's constants, materialized into this block after realm initialization.
    pub constants: Rc<std::cell::RefCell<Box<[Value]>>>,
}

/// The most prototypes of one holder shape an inherited read folds: sibling classes whose
/// prototypes hold the same names share a shape, and each holds its own values.
pub const INHERITED_PROTOTYPES: usize = 4;

/// The activation of a native's callback for calls passing `argc` values (`push_callback_in_lane`),
/// made once per prepared loop: every field but its window, which each call takes from the
/// lane stack, and the window's layout: its `registers`, the `passed` values its parameters
/// bind, whether it `keeps` every value passed after its registers (where a forwarded
/// `arguments` or a sloppy function's legacy reflection can observe those past its
/// parameters), its whole `size` and the `room` its admission needs.
#[derive(Clone, Copy)]
pub struct PreparedShape {
    pub argc: usize,
    pub activation: Activation,
    /// The plain header a callback that keeps nothing pushes instead of `activation`
    /// (`push_prepared_in_lane`); `None` for one that keeps its values. An array step's names the
    /// array steps' trampoline record instead (`array_steps::push_array_step_in_lane`).
    pub header: Option<CallbackHeader>,
    pub registers: usize,
    pub passed: usize,
    pub keeps: bool,
    pub size: usize,
    pub room: usize,
}

pub const EMPTY_CONSTRUCT_PLAN: ConstructPlan = ConstructPlan {
    callee: Value::UNDEFINED,
    callee_layout: (ShapeId::from_raw(0), 0),
    prototype: Value::UNDEFINED,
    shape: ShapeId::from_raw(0),
    header: InlineObjectHeader::EMPTY,
    kind: ConstructPlanKind::Passed,
    fields: 0,
    parameters: [0; CONSTRUCT_PLAN_FIELDS],
    defaulted: 0,
    constant: 0,
    computed: 0,
    classes: [FieldClass::Passed; CONSTRUCT_PLAN_FIELDS],
    operators: [0; CONSTRUCT_PLAN_FIELDS],
    fallbacks: [Value::UNDEFINED; CONSTRUCT_PLAN_FIELDS],
    forwarded: None,
    nested: None,
    super_parent: Value::UNDEFINED,
};

/// A `ScriptCallTarget::forwarded_method` that names no record. A program with more distinct
/// forwarding bodies than the index spans leaves the rest unrecorded.
pub const NO_FORWARDED_METHOD: u16 = u16::MAX;

impl InheritedConstant {
    /// The values `holders` (prototype link, value, and the prototypes from the link to the
    /// holder) give; `None` where there are none or more than the read folds.
    #[inline]
    pub fn of(holders: impl IntoIterator<Item = (u32, Value, u8)>) -> Option<Self> {
        let mut constant = Self {
            values: [(0, Value::UNDEFINED); INHERITED_PROTOTYPES],
            depths: [0; INHERITED_PROTOTYPES],
            count: 0,
        };
        for (link, value, depth) in holders {
            let at = usize::from(constant.count);
            *constant.values.get_mut(at)? = (link, value);
            constant.depths[at] = depth;
            constant.count += 1;
        }
        (constant.count > 0).then_some(constant)
    }

    /// These values and `other`'s, each prototype once; `None` where a prototype holds two
    /// values or there are more than the read folds. A prototype both name keeps the longer
    /// chain, which covers the shorter.
    pub fn joined(self, other: Self) -> Option<Self> {
        let mut values: Vec<(u32, Value, u8)> = self
            .values()
            .iter()
            .zip(self.depths)
            .map(|((link, value), depth)| (*link, *value, depth))
            .collect();
        for ((prototype, value), depth) in other.values().iter().zip(other.depths) {
            match values.iter_mut().find(|(known, _, _)| known == prototype) {
                Some((_, held, _)) if held != value => return None,
                Some((_, _, known)) => *known = (*known).max(depth),
                None => values.push((*prototype, *value, depth)),
            }
        }
        Self::of(values)
    }
}

impl InheritedConstant {
    #[inline]
    pub fn values(&self) -> &[(u32, Value)] {
        &self.values[..usize::from(self.count)]
    }
}

impl Clone for FrozenAssumptions {
    fn clone(&self) -> Self {
        Self {
            invalidation: self.invalidation.clone(),
            globals: self.globals.clone(),
            fields: self.fields.clone(),
            watch: self.watch.clone(),
            constants: self.constants.clone(),
        }
    }
}

/// Each occupied slot owns the plan and the dependency that keeps it valid. Most lanes
/// never construct anything, and even a lane with constructors needs only the plans it uses.
pub struct ConstructPlans(Box<[Option<Box<WatchedPlan>>; CONSTRUCT_PLANS]>);

struct WatchedPlan {
    plan: ConstructPlan,
    watch: crate::heap::PrototypeValueWatch,
}

impl Default for ConstructPlans {
    fn default() -> Self {
        Self(Box::new([const { None }; CONSTRUCT_PLANS]))
    }
}

impl ConstructPlans {
    /// Reuse a displaced plan's storage, severing its subscriptions before adding new ones.
    pub fn install(&mut self, index: usize, plan: ConstructPlan) {
        let entry = WatchedPlan {
            plan,
            watch: crate::code_dependencies::new_dependency(),
        };
        match &mut self.0[index] {
            Some(previous) => **previous = entry,
            slot => *slot = Some(Box::new(entry)),
        }
    }

    #[inline(always)]
    pub fn holds(&self, index: usize, callee: Value) -> bool {
        self.0[index]
            .as_ref()
            .is_some_and(|entry| entry.plan.callee == callee && entry.watch.is_published())
    }

    /// Callers extending a proof already have the index of an installed plan.
    pub fn watch(&self, index: usize) -> crate::heap::PrototypeValueWatch {
        self.0[index]
            .as_ref()
            .expect("installed plan")
            .watch
            .clone()
    }

    pub fn iter(&self) -> impl Iterator<Item = &ConstructPlan> {
        self.0.iter().flatten().map(|entry| &entry.plan)
    }
}

/// Only an installed plan's index reaches a plan consumer.
impl std::ops::Index<usize> for ConstructPlans {
    type Output = ConstructPlan;

    #[inline(always)]
    fn index(&self, index: usize) -> &Self::Output {
        &self.0[index].as_ref().expect("installed plan").plan
    }
}

impl std::ops::IndexMut<usize> for ConstructPlans {
    fn index_mut(&mut self, index: usize) -> &mut Self::Output {
        &mut self.0[index].as_mut().expect("installed plan").plan
    }
}

#[cfg(test)]
mod slot_tests {
    use super::*;

    #[test]
    fn a_replacement_owns_its_own_proof() {
        let mut plans = ConstructPlans::default();
        let plan = EMPTY_CONSTRUCT_PLAN;
        assert_eq!(plans.iter().count(), 0);
        assert!(!plans.holds(0, plan.callee));
        plans.install(0, plan);
        let previous = plans.watch(0);
        plans.install(0, plan);
        previous.retire();
        assert!(plans.holds(0, plan.callee));
        plans.watch(0).retire();
        assert!(!plans.holds(0, plan.callee));
        assert_eq!(plans.iter().count(), 1);
    }
}
