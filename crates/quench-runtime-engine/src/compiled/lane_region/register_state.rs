use super::*;

#[path = "register_state/rotated.rs"]
mod rotated;
use rotated::rotated_edges;

/// Per block leader that a later PC enters (a loop's header, or a rotated body a latch enters), its forward edges and
/// the last PC that enters it (`Lowering::carry_typed_views`). The entry `start` has edges no instruction names: none.
pub(super) fn loop_carries(
    instructions: &[WideInstruction],
    leaders: &BitSet,
    start: usize,
) -> BTreeMap<usize, (usize, usize)> {
    let mut edges: BTreeMap<usize, (usize, Option<usize>)> = BTreeMap::new();
    let mut add = |pc: usize, target: usize| {
        if !leaders.contains(target) || target == start {
            return;
        }
        let entry = edges.entry(target).or_insert((0, None));
        if target > pc {
            entry.0 += 1
        } else {
            entry.1 = Some(entry.1.map_or(pc, |last: usize| last.max(pc)))
        }
    };
    for (pc, instruction) in instructions.iter().enumerate() {
        for target in successors(pc, *instruction) {
            add(pc, target);
        }
    }
    rotated_edges(instructions, &mut add);
    edges
        .into_iter()
        .filter_map(|(pc, (forward, last))| Some((pc, (forward, last?))))
        .collect()
}

/// A typed array view an access proved (`Proofs::typed`): the register holding the base, its native kind, the view's elements and
/// length, whether it was proved for stores (which also answers reads), and whether an instruction that may change a view
/// ran since (`kept`): a kept view is the same view once the code holds views (`Lowering::typed_view_of`).
#[derive(Clone, Copy, PartialEq)]
pub(super) struct TypedProof {
    pub(super) register: Register,
    pub(super) kind: quench_runtime::tier_surface::TypedArrayKind,
    pub(super) values: ir::Value,
    pub(super) length: ir::Value,
    pub(super) writable: bool,
    pub(super) kept: bool,
}

/// Semantic proof and active machine view; tagged bits may also be current.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct RegisterFact {
    pub(super) value: VerifiedFact,
    pub(super) tagged: TaggedView,
}

/// A current tagged view is either an entry/join variable or a dominating SSA value.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum TaggedView {
    Unavailable,
    Variable,
    Value(ir::Value),
}

impl TaggedView {
    pub(super) fn current(self) -> bool {
        self != Self::Unavailable
    }
}

impl RegisterFact {
    pub(super) fn admit(value: Fact) -> Option<Self> {
        Some(Self {
            value: value.verified()?,
            tagged: if value.representation == Representation::Tagged {
                TaggedView::Variable
            } else {
                TaggedView::Unavailable
            },
        })
    }

    pub(super) fn definition(ty: Type, representation: Representation) -> Self {
        Self::admit(Fact {
            ty,
            representation,
            binding: BindingTime::Dynamic,
            proof: Proof::Definition,
            projection: Projection::Exact,
        })
        .expect("semantic operation's result type matches its representation")
    }

    pub(super) fn canonical() -> Self {
        Self::admit(Fact::tagged(BindingTime::Location, Proof::CanonicalValue))
            .expect("canonical tagged value")
    }
}

pub(super) struct Registers {
    pub tagged: Vec<Variable>,
    /// Each register's int32, 64-bit integer and float64 views, declared at their first use: most
    /// registers never take one, and the SSA builder's tables grow with variables times blocks. A
    /// view read before any definition reads zero, as only a state that defined it reads it.
    pub int: Vec<Option<Variable>>,
    pub long: Vec<Option<Variable>>,
    pub float: Vec<Option<Variable>>,
}

/// The compile-time state of the instruction being lowered.
#[derive(Clone)]
pub(super) struct State {
    pub(super) values: Vec<RegisterFact>,
    pub(super) proofs: LocalProofs,
    /// What the jump just stepped proved of a register along each of its edges
    /// (`Frame::refine`), applied to the successors' states (`State::narrow`) once it branches.
    pub(super) refinements: smallvec::SmallVec<
        [(quench_runtime::staged::Edge, Register, Type); INLINE_EDGE_REFINEMENTS],
    >,
    /// Receivers kept as their field values (`virtual_objects`), each live in its register.
    pub(super) virtuals: smallvec::SmallVec<[virtual_objects::VirtualObject; 1]>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct FieldValue {
    /// Receiver home until its next definition (`None` is the fixed `this`).
    pub(super) owner: Option<Register>,
    pub(super) atom: Atom,
    pub(super) value: ir::Value,
    pub(super) ty: Type,
}

/// Available object and value proofs saved at control-flow edges. Register types
/// belong to the shared dataflow analysis and need no duplicate snapshots.
#[derive(Clone, Default)]
pub(super) struct LocalProofs {
    /// Direct-object proofs by owner, until an effect that may change the object retires
    /// them: a register's, and in the final entry fixed `this`'s.
    pub(super) headers: Vec<Option<ObjectHeader>>,
    /// The owners of `headers` whose proof a read made, which may name a function's record
    /// (`ObjectHeader::prove_readable`): a store proves them again as objects.
    pub(super) readable: BitSet,
    /// A fixed receiver (`None`) or register's complete own-slot projection.
    pub(super) layouts: BTreeMap<(Option<Register>, u32), CheckedObject>,
    /// The projection of the realm's global object a held slot's access proved (`call_out::global_layout`),
    /// until an effect that may move the property arena retires it, as `layouts`.
    pub(super) global: Option<(CheckedObject, usize)>,
    /// The exact shape a register's object had before a call (`kept_shapes.rs`), which the code
    /// holds again at the register's next use where the VM holds the shape stable.
    pub(super) kept_shapes: BTreeMap<Register, u32>,
    /// Registers holding the receiver, whose facts the entry proved.
    pub(super) receivers: BTreeSet<Register>,
    /// Immutable reads; receiver definitions and memory effects retire these facts.
    pub(super) fields: smallvec::SmallVec<[FieldValue; INLINE_FIELD_BINDINGS]>,
    /// Pure ToInt32 results, separate from each source value's semantic type.
    pub(super) int32_projections: smallvec::SmallVec<
        [(ir::Value, quench_runtime::staged::Int32<ir::Value>); INLINE_NUMBER_PROJECTIONS],
    >,
    /// Number views of tagged values a test proved (`frame_operands::register_number_value`): a
    /// second register defined as the same value (`p.x * p.x`) takes the double without a test.
    pub(super) numbers: smallvec::SmallVec<
        [(ir::Value, quench_runtime::staged::Float64<ir::Value>); INLINE_NUMBER_PROJECTIONS],
    >,
    /// Dense array views by the tagged base they prove, until an instruction that could change an array's storage (`retains_array_views`).
    pub(super) arrays:
        smallvec::SmallVec<[(ir::Value, super::super::DenseArrayView); INLINE_ARRAY_VIEWS]>,
    /// Typed array views by the tagged base and the observed kind they prove (`row_or_typed`'s typed-only row), retired
    /// as `arrays` are: a later access of the same base and kind takes the view without proving it again.
    pub(super) typed: smallvec::SmallVec<[TypedProof; INLINE_ARRAY_VIEWS]>,
    /// The dense capture views (values, length) a frameless admission of an inlined callee gave, by the
    /// callee's value: its frame's reads take them, all dominated by the one admission (`Lowering::admitted_captures`).
    pub(super) admitted_captures:
        smallvec::SmallVec<[(ir::Value, (ir::Value, ir::Value)); INLINE_CAPTURE_ADMISSIONS]>,
    /// Whether this block read the code's invalidation word since the last helper that may change a Stable fact's subject
    /// (run JavaScript, write a prototype, name a method): every Stable fact the code folded holds until such a helper (`Lowering::hold_stable`).
    pub(super) stable: bool,
    /// Whether this block proved the realm its global reads were compiled against active (`Lowering::hold_global`).
    pub(super) realm: bool,
    /// Whether this block proved the run's stores specialized (`JsStepDispatch::stores_specialized`, a
    /// constant of the run), so a store of an unnamed atom tests only the invalidation word (`Lowering::online_store_held`).
    pub(super) specialized: bool,
    /// Registers whose lane-frame slot holds their current tagged value (`Lowering::home_written`): a
    /// definition retires one, so a call writes back only what changed since the last write-back.
    pub(super) homed: BitSet,
}

impl LocalProofs {
    /// Keeps the typed views past an instruction that may change one: the next access takes a kept view only
    /// where the code holds views (`Lowering::typed_view_of`), else proves it again.
    pub(crate) fn keep_typed_views(&mut self) {
        for view in &mut self.typed {
            view.kept = true;
        }
    }

    /// Notes that tagged `bits` read as the double `number`: the most recent views win a full
    /// list (a loop body that proves many Numbers keeps the ones its next reads name).
    pub(crate) fn note_number(
        &mut self,
        bits: ir::Value,
        number: quench_runtime::staged::Float64<ir::Value>,
    ) {
        if self.numbers.len() >= NUMBER_LIST_LIMIT {
            self.numbers.remove(0);
        }
        self.numbers.push((bits, number));
    }

    /// Notes the dense capture view `callee`'s admission gave; the oldest view goes once the list is full.
    pub(crate) fn note_admitted_captures(
        &mut self,
        callee: ir::Value,
        view: (ir::Value, ir::Value),
    ) {
        if self.admitted_captures.len() >= INLINE_CAPTURE_ADMISSIONS {
            self.admitted_captures.remove(0);
        }
        self.admitted_captures.push((callee, view));
    }

    pub(super) fn set_readable(&mut self, owner: usize, readable: bool) {
        if readable {
            self.readable.insert(owner);
        } else {
            self.readable.remove(owner);
        }
    }

    /// An admitted existing own-slot write changes only this name. Retire it for every receiver, since distinct receiver values may alias.
    pub(super) fn write_field(&mut self, atom: Atom) {
        self.fields.retain(|field| field.atom != atom);
    }

    /// Keeps the homes `other` also holds, for a state both arrivals reach.
    pub(super) fn meet_homed(&mut self, other: &BitSet) {
        let dropped: Vec<usize> = self
            .homed
            .iter()
            .filter(|register| !other.contains(*register))
            .collect();
        for register in dropped {
            self.homed.remove(register);
        }
    }
}

impl State {
    /// The proofs both `self` and `incoming` hold past a join of the two.
    pub(super) fn join_proofs(&mut self, incoming: &State) {
        // Only the same pre-branch SSA definition can survive both numeric arms.
        self.proofs
            .fields
            .retain(|field| incoming.proofs.fields.contains(field));
        self.join_kept_shapes(incoming);
        self.proofs
            .int32_projections
            .retain(|projection| incoming.proofs.int32_projections.contains(projection));
        self.proofs
            .numbers
            .retain(|projection| incoming.proofs.numbers.contains(projection));
        self.proofs
            .admitted_captures
            .retain(|view| incoming.proofs.admitted_captures.contains(view));
        // A view both arrivals prove is the join's, kept where either arrival kept it (`keep_typed_views`).
        self.proofs.typed.retain_mut(|view| {
            incoming
                .proofs
                .typed
                .iter()
                .find(|other| {
                    TypedProof {
                        kept: view.kept,
                        ..**other
                    } == *view
                })
                .map(|other| view.kept |= other.kept)
                .is_some()
        });
        self.proofs.meet_homed(&incoming.proofs.homed);
    }

    /// Takes back the tagged views `before` held where one path made its own (`TaggedView::Value`, a word
    /// it boxed or read): that word is defined in the path's blocks, which a sibling path or the join past
    /// both does not see. The next read derives the view again where it is made (`frame::register_tagged`).
    pub(super) fn drop_path_views(&mut self, before: &State) {
        for (value, before) in self.values.iter_mut().zip(&before.values) {
            if matches!(value.tagged, TaggedView::Value(_)) && value.tagged != before.tagged {
                value.tagged = before.tagged;
            }
        }
    }

    pub(super) fn canonical(registers: usize) -> Self {
        Self {
            values: vec![RegisterFact::canonical(); registers],
            refinements: smallvec::SmallVec::new(),
            virtuals: smallvec::SmallVec::new(),
            proofs: LocalProofs {
                headers: vec![None; registers + 1],
                readable: BitSet::with_capacity(registers + 1),
                layouts: BTreeMap::new(),
                global: None,
                kept_shapes: BTreeMap::new(),
                receivers: BTreeSet::new(),
                fields: smallvec::SmallVec::new(),
                int32_projections: smallvec::SmallVec::new(),
                numbers: smallvec::SmallVec::new(),
                stable: false,
                realm: false,
                specialized: false,
                arrays: smallvec::SmallVec::new(),
                typed: smallvec::SmallVec::new(),
                admitted_captures: smallvec::SmallVec::new(),
                homed: BitSet::new(),
            },
        }
    }

    /// The facts a jump proved along `edge` (`refinements`), each narrowing its register's type for
    /// the edge's successor.
    pub(super) fn narrow(
        &mut self,
        edge: quench_runtime::staged::Edge,
        refinements: &[(quench_runtime::staged::Edge, Register, Type)],
    ) {
        for &(_, register, ty) in refinements.iter().filter(|(on, ..)| *on == edge) {
            let fact = self.values[usize::from(register)];
            if fact.value.representation == Representation::Tagged
                && ty != fact.value.ty
                && ty.is_subtype(fact.value.ty)
            {
                self.values[usize::from(register)] = RegisterFact {
                    tagged: fact.tagged,
                    ..RegisterFact::definition(ty, Representation::Tagged)
                };
            }
        }
    }

    /// The `headers` index of an owner: a register, or fixed `this` (`None`).
    pub(super) fn header_index(&self, owner: Option<Register>) -> usize {
        owner.map_or(self.values.len(), usize::from)
    }

    /// Native reentry retires shape/storage and function-body admission proofs;
    /// object records and language families stay.
    pub(super) fn call_effect(&mut self) {
        self.proofs.keep_shapes(&self.values);
        self.proofs.fields.clear();
        self.proofs.int32_projections.clear();
        self.proofs.arrays.clear();
        self.proofs.keep_typed_views();
        // Guest code may move a callee's captures or start another admission epoch: the next read probes again.
        self.proofs.admitted_captures.clear();
        self.proofs.headers.fill(None);
        self.proofs.readable.clear();
        self.proofs.layouts.clear();
        self.proofs.global = None;
        self.proofs.stable = false;
        for fact in &mut self.values {
            let unshaped = fact.value.ty.without_object_shape();
            if unshaped != fact.value.ty {
                *fact = RegisterFact {
                    tagged: fact.tagged,
                    ..RegisterFact::definition(unshaped, fact.value.representation)
                };
            } else if fact.value.ty.body_index().is_some() {
                *fact = RegisterFact {
                    tagged: fact.tagged,
                    ..RegisterFact::definition(
                        Type::language(quench_runtime::ValueType::Function),
                        fact.value.representation,
                    )
                };
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ReceiverRecovery {
    Object,
    ObjectOrNullish,
}

impl ReceiverRecovery {
    // HAND-WRITTEN [Operation GetField; Operation LoadThis; dispatches per opcode or row]
    // Why: the u-jit lane lowering decides this instruction's meaning itself instead of projecting its staged row.
    // Delete by: deleting the u-jit lane family whole; the residual (Emit over staged rows) and the b-jit stencils already cover every mode.
    pub(super) fn for_body(body: &quench_runtime::bytecode::Function) -> Self {
        if body.instructions().all(|instruction| {
            !instruction.writes_current_this()
                && !matches!(crate::compiled::decoded(instruction), Some(quench_runtime::staged::Operation::LoadThis { .. }))
                && !instruction.stores_to_this()
                && (!matches!(crate::compiled::performed(instruction), Some(quench_runtime::staged::Operation::GetField { .. })) || matches!(instruction.field_lookup(),
                    Some(FieldLookup::Atom { base, .. }) if base != quench_runtime::bytecode::FieldBase::THIS))
        }) { Self::ObjectOrNullish } else { Self::Object }
    }
}

/// The calls a region's entry admits: the callee bindings it guarded, the invariant receivers it recovers, and the
/// inlined frames each makes (`Entry::calls`, `Entry::call_receivers`).
pub(super) struct EntryCalls {
    pub(super) admitted: smallvec::SmallVec<[(Register, super::super::lane_unit::CallTarget); 2]>,
    pub(super) receivers: smallvec::SmallVec<[(Register, ReceiverRecovery); 2]>,
    pub(super) calls: BitSet,
    pub(super) call_receivers: BitSet,
}

/// Region-wide facts proved at entry.
pub(super) struct Entry {
    pub(super) receiver: LaneReceiver,
    /// This heap's non-null record reservation, fixed for the native run.
    pub(super) object_table: Option<CheckedObjectTable>,
    /// Entry receiver certificates: record locators of `this` (the final entry) and of the
    /// caller registers no unit instruction writes. Records stay put in a run, which
    /// collects nothing; shapes are derived per use.
    pub(super) records: Vec<Option<ObjectRecord>>,
    /// Per folded receiver shape, whether the receiver has it.
    pub(super) receiver_shapes: BTreeMap<u32, Variable>,
    /// Per stored atom, whether the run admits direct stores of it.
    pub(super) store_atoms: BTreeMap<Atom, Variable>,
    /// The running activation's dense capture slots (`EnvironmentSlots::native_dense_view`).
    pub(super) capture_values: Variable,
    pub(super) capture_len: Variable,
    /// Whether those slots admit every direct store (the captures word's `CAPTURE_STORES_BIT`).
    pub(super) capture_stores: Variable,
    /// The word of the storage the activation's environment-owned locals live in (`JsStepDispatch::environment_storage`),
    /// read once at entry and again after an operation that makes an environment (`Lowering::reload_environment`).
    pub(super) environment: Variable,
    pub(super) this: Variable,
    /// Flat per-site immutable slot inputs; no per-operation probe.
    pub(super) fields: smallvec::SmallVec<[(u16, FieldSlotBinding); INLINE_FIELD_BINDINGS]>,
    /// Function-bound numeric calls whose invariant closure was admitted here.
    pub(super) calls: BitSet,
    /// Inlined frames whose invariant receiver needs no boxing on recovery.
    pub(super) call_receivers: BitSet,
}

/// A lane body lowered for the code generator, which may run it on another thread.
#[derive(Default)]
pub(crate) struct LoweredLane {
    pub(crate) region: LoweredRegion,
    pub(crate) clif: Option<String>,
    /// The function's scalar entry (`scalar`), which its direct calls of itself call: compiled beside the body.
    pub(crate) scalar: Option<ir::Function>,
    /// The body's proven entry (`ProvenEntry`): the same body past its parameter guards, and the entry types those guards
    /// test (`LoweredRegion::entry_types`). Its code must be the body's dependencies (`LoweredRegion::stable`).
    pub(crate) proven: Option<(ir::Function, Box<[Type]>)>,
}

/// The direct calls whose result a published callee's summary types (`TypeSummary::result`), as the
/// facts' observed reads: each candidate's summary joins the result, and a candidate without one
/// types none. A returning call (its result is its activation's) and a construction are not typed: the
/// first completes the body with a value its completion does not check, and a construction's result is its receiver.
// HAND-WRITTEN [Operation Call]
// Why: the u-jit lane lowering decides this instruction's meaning itself instead of projecting its staged row.
// Delete by: deleting the u-jit lane family whole; the residual (Emit over staged rows) and the b-jit stencils already cover every mode.
pub(crate) fn call_results(
    direct: &DirectSites,
    instructions: &[WideInstruction],
) -> Vec<super::super::facts::ObservedRead> {
    direct
        .iter()
        .filter_map(|(&pc, callees)| {
            let instruction = *instructions.get(pc)?;
            let Some(quench_runtime::staged::Operation::Call(
                quench_runtime::staged::CallOperation::Site(site),
            )) = crate::compiled::decoded(instruction)
            else {
                return None;
            };
            if site.constructs() || site.returns || instruction.returns_from_frame() {
                return None;
            }
            let ty = callees.iter().try_fold(Type::NEVER, |ty, callee| {
                // SAFETY: the plan owns its direct callees for as long as it lowers (`LoweringJob::direct_sites`).
                let callee = unsafe { &**callee };
                callee.summary().map(|summary| ty.join(summary.result))
            })?;
            (ty != Type::NEVER && ty != Type::ANY).then_some(super::super::facts::ObservedRead {
                pc,
                ty,
                kind: None,
            })
        })
        .collect()
}

/// One typed numeric return edge, materialized after joining all return facts.
pub(super) struct NumberReturn {
    pub(super) block: ir::Block,
    pub(super) fact: VerifiedFact,
}

impl NamedRead {
    /// Whether the read neither stores to a sink nor completes the activation.
    pub(super) fn is_plain(&self) -> bool {
        self.sink.is_none() && self.completes.is_none()
    }
}

/// A named read `get_field` lowers: its base and lookup, the register it reads and the one it defines, the sink it stores
/// to (with the register that owns it) and the record it completes the activation at.
pub(super) struct NamedRead {
    pub(super) base: quench_runtime::bytecode::FieldBase,
    pub(super) lookup: FieldLookup,
    pub(super) register: Option<Register>,
    pub(super) destination: Register,
    pub(super) sink: Option<(Atom, u16)>,
    pub(super) sink_owner: Option<Register>,
    pub(super) completes: Option<u32>,
}

/// The numeric kinds a binary operator has: the arithmetic and bitwise operations it is, or the shared remainder.
#[derive(Clone, Copy)]
pub(super) struct BinaryKinds {
    pub(super) arithmetic: Option<super::super::operations::NumberArithmetic>,
    pub(super) bitwise: Option<super::super::operations::NumberBitwise>,
    pub(super) remainder: bool,
}

impl BinaryKinds {
    /// The kinds of the binary `instruction`.
    // HAND-WRITTEN [Meaning NumericBinary]
    // Why: the u-jit lane lowering decides this instruction's meaning itself instead of projecting its staged row.
    // Delete by: deleting the u-jit lane family whole; the residual (Emit over staged rows) and the b-jit stencils already cover every mode.
    pub(super) fn of(instruction: WideInstruction) -> Self {
        let operator = instruction.binary_operator();
        // `%` is the shared Number remainder; the opcode's denotation is the catalog's, so the
        // meaning is not a second hand-written `Binary` arm.
        let remainder = quench_runtime::staged::meaning::means(
            instruction,
            quench_runtime::staged::meaning::Meaning::NumericBinary,
        ) && operator == super::super::operations::REMAINDER;
        Self {
            arithmetic: crate::compiled::number_arithmetic(instruction, operator),
            bitwise: crate::compiled::number_bitwise(instruction, operator),
            remainder,
        }
    }

    /// Whether the operator is one of the numeric operations, which take Number constants.
    pub(super) fn numeric(self) -> bool {
        self.arithmetic.is_some() || self.bitwise.is_some() || self.remainder
    }
}

/// One invariant read `hoist_reads` makes on its loop's entry edge: its instruction, the loop-field it carries, and the
/// exit its admissions leave through.
pub(super) struct HoistSite {
    pub(super) pc: usize,
    pub(super) instruction: WideInstruction,
    pub(super) owner: Option<Register>,
    pub(super) field: Option<usize>,
    pub(super) exit: ir::Block,
    pub(super) header: usize,
}

#[derive(Clone, Copy)]
pub(super) struct LoopRead {
    pub(super) value: Variable,
    pub(super) ty: Type,
    pub(super) representation: Representation,
    /// The read's actual entry proof, valid while the qualified loop cannot
    /// replace this receiver or change its shape. Never inferred from feedback.
    pub(super) receiver: Option<(Register, Type)>,
    pub(super) header: Option<ObjectHeader>,
    /// The word an induction value (`representation` `Int64`) advances by at each step of its counter.
    pub(super) step: Option<Variable>,
}

#[derive(Clone, Copy)]
pub(super) struct InvariantRead {
    pub(super) pc: usize,
    /// The canonical caller home supplying a field receiver at loop entry.
    pub(super) owner: Option<Register>,
    /// Whether a root-held binding it reads stays put: its loop stores no global object field.
    pub(super) rooted: bool,
    /// The caller register a function-bound inlined capture read takes its closure from, where the
    /// loop neither writes it nor reads the callee again: the closure it holds at entry is the one
    /// every iteration reads from, so the read is hoisted to the entry edge (`entry_callee`).
    pub(super) callee: Option<Register>,
}

/// A hoisted view: its base, its elements' address and count, and in a typed region the
/// array's `TypedArrayKind` discriminant.
#[derive(Clone, Copy)]
pub(super) struct ArrayVariables {
    pub(super) bits: Variable,
    pub(super) values: Variable,
    /// The element count: a dense backing's `u32` as `i32`, a typed array's as `i64`.
    pub(super) length: Variable,
    pub(super) kind: Variable,
    /// A dense array's room for appends (`dense_appends`) as `i32`: zero until a reserve proves it.
    pub(super) room: Variable,
}

/// A STORE-site projection admitted on entry to a storage-preserving loop.
/// The record is physical receiver identity, not merely an equal shape.
#[derive(Clone, Copy)]
pub(super) struct LoopStore {
    pub(super) header: ObjectHeader,
    pub(super) address: ir::Value,
    pub(super) packed_range: Option<IntRange>,
    /// The domain the entry admitted for the store (`Type::NUMBER` where the slot keeps raw
    /// doubles, which the carried Number stores as is; `Type::INT32` otherwise).
    pub(super) domain: Type,
}
