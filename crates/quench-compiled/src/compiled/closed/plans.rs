//! The plans the caller reads off its layout facts for one instruction (`ClosedPlans`), and the planned places and facts
//! they name: field, store, element, slot and environment plans, and the operand facts an operator reads by (`Absence`).
use super::*;
use quench_runtime::staged::demand::WrapProof;
use quench_runtime::staged::lifetime::{Passable, ProofTable, Ticket};
use quench_runtime::staged::proofs::MessageSource;
use quench_facts::held::{StoredProof, StoredValue};
use crate::compiled::plan_facts::PlanFacts;

/// A store proof a plan names by ticket (`ClosedProofs`), minted fresh by each query.
pub type StoredTicket = Ticket<StoredProof>;

/// Where a field read of the running instruction is, by the closed program's layout facts: a sealed
/// record's place, or a value the caller already holds (a method or prototype the build knows, `None`,
/// or a host value it read at the edge) with its representation.
#[derive(Debug, Clone, Copy)]
pub enum FieldAt {
    Sealed(staged::sealed::Place),
    Known(Option<(ir::Value, Rep)>),
}

/// Where a field store of the running instruction goes: a sealed record's place, with the proof its value carries
/// (`StoredProof`, built by the solve's `Proofs::store_proof`: a record's `StoreProof`, or none for a scalar), or nowhere
/// (a store the build made, a prototype's method).
#[derive(Debug, Clone, Copy)]
pub enum StoreAt {
    Sealed(staged::sealed::Place, StoredTicket),
    /// A field a register keeps in `variable`, of representation `rep`: the store defines the variable from the value's
    /// word converted to `rep`, under `proof` (`ClosedFrame::variable_store`).
    Variable {
        variable: quench_emit::Variable,
        rep: Rep,
        proof: StoredTicket,
    },
    Folded,
}

/// One field a populated record literal stores into the record it makes (`ClosedPlans::literal`): the field's sealed
/// place, the register its value is in, and the proof that the value may be stored there.
#[derive(Debug, Clone, Copy)]
pub struct LiteralField {
    pub place: staged::sealed::Place,
    pub register: Register,
    pub proof: StoredTicket,
}

/// A record the lowering emitted for the running instruction: its word, and the lifetime its placement proof gave it.
/// Built by the lowering from a `Placed` proof only, so the word is never an unproven record's.
#[derive(Debug, Clone, Copy)]
pub struct AllocatedRecord {
    word: ir::Value,
    held: quench_facts::held::HeldLifetime,
}

impl AllocatedRecord {
    /// The record at `word`, whose lifetime its proof gave as `held`.
    pub fn new(word: ir::Value, held: quench_facts::held::HeldLifetime) -> Self {
        Self { word, held }
    }

    /// The word the record is addressed by.
    pub fn word(self) -> ir::Value {
        self.word
    }

    /// The lifetime the record's placement proof gave it.
    pub fn held(self) -> quench_facts::held::HeldLifetime {
        self.held
    }
}

/// Where an element read of a closed array literal is: its word in the sealed array at the fixed index, at
/// the place past the word the key's int32 indexes (a key its fact bounds into the literal: `Indexed`, the
/// place's offset from that word), or the value the caller already holds (an element it keeps in a
/// variable, defined once and never written after).
#[derive(Debug, Clone, Copy)]
pub enum ElementAt {
    Sealed(staged::sealed::Place),
    Indexed(staged::sealed::Place),
    /// The element at the index another register holds, at `element` past it: a key that is that register plus a
    /// constant (`element`'s offset its words), whose read shares the register's scaled address.
    Offset {
        element: staged::sealed::Place,
        key: Register,
        /// A growing array's values' address (`Through`), else the literal's own words.
        through: Option<ir::Value>,
    },
    /// The element at the index of a growing array, whose record holds its values' address at `values`: the
    /// element at that index of those values, at `element`.
    Through {
        values: ir::Value,
        element: staged::sealed::Place,
    },
    Known(ir::Value, Rep),
    /// The element a covered access of a fast loop copy reads at its stepped address (`StepAt`), at `element`.
    Stepped {
        step: StepAt,
        element: staged::sealed::Place,
    },
    /// The element at a key that is an int32 in the literal's bounds or absent (`undefined` or `null`, which name no
    /// element, so the read is `undefined`): the word at `index` (the key's int32, 0 where it is absent, which every
    /// literal of a word holds; a growing array's unclamped, read only where `present` holds), and `absent`, the word
    /// the result holds for `undefined`, where `present` is false. A growing array's (`through`, its record's place
    /// of its values' address) reads among those values.
    Optional {
        element: staged::sealed::Place,
        index: ir::Value,
        present: ir::Value,
        absent: Absent,
        through: Option<ir::Value>,
    },
}

/// The word a planned read holds where its key is absent: `undefined`'s word of a pointer type, or, beside a binary64
/// element, `undefined`'s Number-or-undefined binary64 (`ValueLayout::UNDEFINED_NUMBER`). The plan names it; the read
/// builds it on the path the key is absent on, so the in-range path holds no constant.
#[derive(Debug, Clone, Copy)]
pub enum Absent {
    Word(ir::Type, i64),
    UndefinedNumber,
}

impl Absent {
    pub(super) fn ty(self) -> ir::Type {
        match self {
            Absent::Word(ty, _) => ty,
            Absent::UndefinedNumber => ir::types::F64,
        }
    }

    /// Whether a read of an int32 `element` that holds this word where its key names no element defines the
    /// int32-or-absent word (`Rep::Optional`): the int32 sign-extended where it reads one, this absent word else.
    fn widens(self, element: staged::sealed::Place) -> bool {
        element.held == staged::sealed::Held::Int32
            && matches!(self, Absent::Word(ty, _) if ty == ir::types::I64)
    }

    /// Whether a read of a boolean `element` (`Held::Byte`) that holds this word where its key names no element defines
    /// the boolean-or-absent word (`Rep::MaybeByte`): the element's boolean where it reads one, this absent word else.
    fn boolean(self, element: staged::sealed::Place) -> bool {
        element.held == staged::sealed::Held::Byte
            && matches!(self, Absent::Word(ty, _) if ty == ir::types::I64)
    }

    pub(super) fn materialize(self, builder: &mut Builder<'_>) -> ir::Value {
        match self {
            Absent::Word(ty, word) => closed_code::constant(builder, ty, word),
            Absent::UndefinedNumber => {
                closed_code::absent_number(builder, staged::closed_numbers::Absent::Undefined)
            }
        }
    }
}

/// The write of an environment cell (`SlotAt::Sealed`): the cell's proven representation, which decides how a value
/// enters it, and the proof its value may live in the cell's home (`EnvironmentCell::store`).
#[derive(Debug, Clone, Copy)]
pub struct CellWrite {
    pub rep: Option<staged::proofs::ClosedRep>,
    pub store: StoredTicket,
}

/// A slot of an environment record (`ClosedPlans::slot`): the record `links` parent links out from `record` (each
/// link the record's word 0) holds it at `place`, and a write carries the `CellWrite` its value enters the cell by;
/// `Known` where every value the slot holds is one the build holds whole, so nothing is read or written.
#[derive(Debug, Clone, Copy)]
pub enum SlotAt {
    Sealed {
        record: ir::Value,
        links: u16,
        place: staged::sealed::Place,
        write: Option<CellWrite>,
    },
    Known,
}

/// An element definition of a closed array literal: its word in the sealed array, whether the value is an
/// int32 the element holds as a binary64, and the variable the caller keeps the element in, if any.
#[derive(Debug, Clone, Copy)]
pub struct ElementWrite {
    pub place: staged::sealed::Place,
    pub widen: bool,
    /// The proof the value may be held in the array's home (`Proofs::element_store_proof`).
    pub store: StoredTicket,
    pub kept: Option<quench_emit::Variable>,
}

/// An indexed store into a closed array literal (`SetIndex`) at a key its fact bounds into the literal: the
/// element's place past the word the key's int32 indexes, and whether the value is an int32 the element holds
/// as a binary64. The literal's elements are joined over every store, so no read keeps one in a variable.
#[derive(Debug, Clone, Copy)]
pub struct ElementStore {
    pub place: staged::sealed::Place,
    pub widen: bool,
    /// The proof the value may be held in the array's home (`Proofs::element_store_proof`).
    pub store: StoredTicket,
    /// A growing array's store: the element at the key among the values its header holds in `through`, read after the
    /// value is computed and after any growth.
    pub through: Option<Register>,
    /// The growth a key past the array's length needs, checked at the store after its value is computed.
    pub grow: Option<ElementGrow>,
    /// A covered store the fast copy addresses from its counter (`StepAt`): no key, no growth, no `through`.
    pub step: Option<StepAt>,
}

/// A covered access the fast copy addresses from its loop counter: `address` is the array's elements advanced by the
/// key's entry offset (in bytes), and the key is `address` plus the counter register `index`'s int32 scaled by the element
/// size, so the access needs no key register of its own.
#[derive(Debug, Clone, Copy)]
pub struct StepAt {
    pub address: ir::Value,
    pub index: Register,
    /// Whether `index` holds a non-negative int32 wherever the access runs (a key a guard covers), so it widens by
    /// zero-extension, which the 32-bit operation that wrote it already did.
    pub non_negative: bool,
}

/// The message an Error record's construction holds, planned with its row (`ClosedPlans::error_message`): the place the
/// record keeps its message at, where the message's word comes from (`MessageSource`), and the proof its word carries.
#[derive(Debug, Clone, Copy)]
pub struct ErrorMessagePlan {
    pub place: staged::sealed::Place,
    pub source: MessageSource,
    pub store: StoredTicket,
    /// The word of the empty string, where the message is the empty string (`MessageSource::Empty`): planned, since the
    /// data it names is the driver's.
    pub empty: Option<ir::Value>,
}

/// The message write of the running construction, its proof minted fresh (`ClosedPlans::message_write`). Linear: the write
/// spends the proof, so the driver writes it once, after the record it names is allocated.
pub struct MessageWrite {
    pub place: staged::sealed::Place,
    pub source: MessageSource,
    pub proof: StoredProof,
    pub empty: Option<ir::Value>,
}

impl MessageWrite {
    /// Writes `word`, the message's word (its `source`'s), into `record`, the Error record a construction made: the one
    /// store the plan names (`optic::PlaceLens::put`).
    pub fn write(self, builder: &mut Builder<'_>, record: ir::Value, word: ir::Value) {
        field_write(builder, record, self.place, StoredValue::with(word, self.proof));
    }
}

/// The plans of the running instruction, which the caller reads off its layout facts: at most one
/// field read and one store (`staged::PlanSource`), since a step is one instruction, and whether the
/// caller realizes the call the instruction names (`call`: a closed function or a host edge it knows), and
/// whether the operands' facts decide a generic step's domain (`generic`: a comparison of two numbers or two
/// objects' addresses).
#[derive(Default)]
pub struct ClosedPlans {
    pub field: Option<FieldAt>,
    pub store: Option<StoreAt>,
    pub call: bool,
    /// The call the row makes reads the clock (`Target::Clock`): the frame defines its reading as the call's result, by
    /// its edges (`ClosedFrame::host_call`).
    pub clock: bool,
    /// The call the row makes writes a line of output (`Target::Line`): the frame writes it by its edges
    /// (`ClosedFrame::host_call`).
    pub line: bool,
    /// The host step the row converts or concatenates a text by (`Host::TextNumber`, `Host::Concatenate`): the frame answers
    /// it by its edges (`ClosedFrame::host_word`), where `host` holds no value for it.
    pub text: Option<quench_runtime::staged::proofs::Host>,
    /// The word of the assertion text, where the row is an undecided `assert` with no message (`Host::Assert`): the static
    /// data the closed program declares, planned with its row (`ClosedFrame::raise_assertion` raises it).
    pub assertion: Option<ir::Value>,
    pub unobserved_return_count: bool,
    pub generic: bool,
    /// One linear proof per wrapping sum, held directly by this instruction.
    pub truncated_sum: Option<WrapProof>,
    /// The row's result is a tagged Number (`ClosedRep::Tagged`): the Number row boxes its result as the tagged word and
    /// reads its Number operands as tagged words (`ClosedFrame::tagged_number_fact`).
    pub tagged: bool,
    /// The operands' facts type the Number row binary64 (an int32 update whose range leaves int32): its
    /// int32 operand reads decline, so the row takes its binary64 arm.
    pub float: bool,
    /// Every binary64 operand of the bitwise operator is within int32's range (a truncation is its ToInt32, NaN as 0): its
    /// ToInt32 is the truncation alone (`staged::int32::truncated_int32`), with no range or exactness test.
    pub truncated: bool,
    /// The row's environment steps (`LocalStep::Load`, `Store`) and frame-local rows are the
    /// caller's frame slots (`Homes::local_load`, `local_store`): a closed function's environment is
    /// scalar-replaced into its frame, as its own locals are.
    pub environment: bool,
    /// The definite-initialization fact of the running function (`bytecode::Initialized`), proven at the edge:
    /// a checked local row on a slot it holds is the plain row (`Operation::initialized`), with no test.
    pub initialized: Option<quench_runtime::bytecode::InitializedSlot>,
    /// The Static truthiness of a conditional jump's register under the jump's own rule (a value the build holds
    /// whole, as `undefined` or a closure): the jump is decided (`Operation::decided`), with no test.
    pub truth: Option<bool>,
    /// The shared solver's proof that the row transfers a compile-time value.
    pub static_result: Option<staged::proofs::StaticResult>,
    /// The environment slot an environment-local or capture row reads or writes (`SlotAt`): a function whose
    /// closures share its locals keeps them in a record, as each closure's captures read them.
    pub slot: Option<SlotAt>,
    /// The row reads the closed function's `this`, an object the caller holds (`Homes::this`): `LoadThis`.
    pub this: bool,
    /// The record the instruction allocates, where the caller placed it (an arena, a stack slot or a static image, by
    /// the literal's lifetime): the row's allocation is that record's word (`AllocationFrame::allocate_value`).
    pub allocated: Option<AllocatedRecord>,
    /// The fields a populated record literal stores into the record it makes (`allocated`), in key order: each one is
    /// written after the record's word is placed (`ClosedFrame::allocate_value`), so the literal's record is whole.
    pub literal: Vec<LiteralField>,
    /// The element an indexed read reads (`ElementFrame::planned_element`).
    pub element_read: Option<ElementAt>,
    /// A typed view with a proved index into an activation-local slot.
    pub local_element: Option<(staged::abstract_objects::ViewAccess, ir::StackSlot)>,
    /// The element a literal's definition writes (`AllocationFrame::define_element`).
    pub element_write: Option<ElementWrite>,
    /// The element an indexed store writes (`ElementFrame::planned_element_store`).
    pub element_store: Option<ElementStore>,
    /// The atom an indexed access's key names, where the caller proved the key a Static string its program's key
    /// rule classifies named (`KeyRule::classify`): the access is the named read or store of that atom, by `field` or
    /// `store` (`ElementFrame::named_key`).
    pub named: Option<quench_runtime::bytecode::Atom>,
    /// The value of the VM step a row leaves to its frame (`Frame::general_unary`, `general_binary`, `LoadElement`), which
    /// the caller computed at the program's edge (a host string's Number, a concatenation it holds as Static
    /// pieces): the row's general arm takes it in place of a VM (`NumericFrame::general_operators`).
    pub host: Option<(ir::Value, Rep)>,
    /// The ReferenceError a read of a name no binding holds raises, which the caller built at the program's edge: the
    /// name is unbound (`GlobalBinding::Unbound`), and the row raises the error.
    pub unbound: Option<ir::Value>,
    /// The row is a branch table whose selector the caller holds as an int32 (a dense `switch`'s, `IntCaseIndex`):
    /// it ends in `Flow::Table`.
    pub table: bool,
    /// An `await` resumes at once with the value it awaits, which the caller proved settled with nothing else
    /// pending (`Operation::resumed`): the row is the value's move.
    pub resumes: bool,
    /// The running loop's iterator closes on its own path, which the caller proved holds no abrupt exit: the cleanup
    /// entry is the caller's Static fact, and `IteratorCleanupPush` and `IteratorCleanupPop` emit nothing.
    pub cleanup: bool,
    /// How the operator reads an operand that may be `undefined` or `null` (`Absence`), as the caller's facts name it.
    pub absence: Absence,
    /// The block the row's miss leaves to, where the caller restarts the run on an exact fallback: a row that checks
    /// a fact (an int32 overflow, `Overflow::Exit`) keeps its test and goes there where it fails.
    pub trap: Option<ir::Block>,
    /// The blocks of the running instruction's ordinary successors, in `instruction_successors` order (a conditional
    /// jump's fall-through, then its taken target), where a flow row realizes its jump or branch itself (`step`).
    pub successors: [Option<ir::Block>; 2],
    /// The message an Error record's construction (`Target::Allocated`, `Target::SuperError`) holds, planned with the row.
    pub error_message: Option<ErrorMessagePlan>,
    /// The proofs the plans name by ticket: each query mints the proof it reads (`ClosedProofs`).
    pub proofs: ClosedProofs,
    /// The argument proofs of a call's passed words (`Passable`), one per argument and receiver.
    pub passable: ProofTable<Passable>,
    /// The plan of the call the row makes, where its target is a direct call (`Target::Direct`, `Target::Super`): the
    /// solve's edge test of it, emitted by the frame in the row (`ClosedFrame::guarded_call`).
    pub call_plan: Option<CallPlan>,
}

/// Copyable store plans name their linear proofs by ticket.
pub type ClosedProofs = ProofTable<StoredProof>;

/// How an operator reads a Number operand that may be absent: a Number-or-absent binary64 holds `undefined` as NaN and
/// `null` as `ValueLayout::NULL_NUMBER`, an int32-or-absent word as `ValueLayout::ABSENT_INT32` and `ValueLayout::NULL_INT32`,
/// a Number-or-undefined binary64 `undefined` as `ValueLayout::UNDEFINED_NUMBER`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Absence {
    /// As NaN, which no number equals: an operator with no absent operand, or an equality with one.
    #[default]
    Nan,
    /// `null` as 0, `undefined` as NaN: a relation or arithmetic (`closed_code::null_as_zero`).
    NullZero,
    /// An equality of two operands that may both be absent (`staged::compare::PairFact::Absent`).
    Equal,
}

impl staged::property::PlanSource for ClosedPlans {
    type Read<'a> = staged::property::FieldPlan<'a>;

    fn field_plan(
        &self,
        _lookup: quench_runtime::bytecode::FieldLookup,
    ) -> Option<staged::property::FieldPlan<'_>> {
        Some(match self.field? {
            FieldAt::Sealed(place) => staged::property::FieldPlan::Sealed(place),
            FieldAt::Known(_) => staged::property::FieldPlan::Known,
        })
    }
    fn store_plan(&self, _site: u16) -> Option<staged::property::StorePlan<'_>> {
        Some(match self.store? {
            StoreAt::Sealed(place, _proof) => staged::property::StorePlan::Sealed(place),
            StoreAt::Variable { .. } => staged::property::StorePlan::Variable,
            StoreAt::Folded => staged::property::StorePlan::Folded,
        })
    }
    fn stored_proof(&self, _site: u16) -> Option<quench_facts::held::StoredProof> {
        match self.store? {
            StoreAt::Sealed(_, ticket) | StoreAt::Variable { proof: ticket, .. } => Some(self.proofs.mint(ticket)),
            StoreAt::Folded => None,
        }
    }
}

impl PlanFacts for ClosedPlans {
    fn this(&self) -> bool {
        self.this
    }
    fn slot(&self) -> bool {
        self.slot.is_some()
    }
    fn host(&self) -> bool {
        self.host.is_some()
    }
    fn text(&self) -> bool {
        self.text.is_some()
    }
    fn generic(&self) -> bool {
        self.generic
    }
    fn allocated(&self) -> bool {
        self.allocated.is_some()
    }
    fn element_write(&self) -> bool {
        self.element_write.is_some()
    }
    fn local_element(&self) -> bool {
        self.local_element.is_some()
    }
    fn element_read(&self) -> bool {
        self.element_read.is_some()
    }
    fn element_store(&self) -> bool {
        self.element_store.is_some()
    }
    fn named(&self) -> bool {
        self.named.is_some()
    }
    fn environment(&self) -> bool {
        self.environment
    }
    fn store(&self) -> bool {
        self.store.is_some()
    }
    fn cleanup(&self) -> bool {
        self.cleanup
    }
    fn field(&self) -> bool {
        self.field.is_some()
    }
    fn call(&self) -> bool {
        self.call
    }
    fn unbound(&self) -> bool {
        self.unbound.is_some()
    }
    fn table(&self) -> bool {
        self.table
    }
}

impl ClosedPlans {
    /// The message write the running construction makes (`error_message`), its proof minted fresh, or none.
    pub fn message_write(&self) -> Option<MessageWrite> {
        let plan = self.error_message?;
        Some(MessageWrite { place: plan.place, source: plan.source, proof: self.proofs.mint(plan.store), empty: plan.empty })
    }

    /// The value and representation a field read defines, where this plan reads one (a step's word
    /// that the row did not define itself).
    pub(super) fn defined(&self, word: ir::Value) -> Option<(ir::Value, Rep)> {
        if let Some((access, _)) = self.local_element {
            return (!access.write()).then_some((word, if access.integer() { Rep::Int32 } else { Rep::Float64 }));
        }
        self.element_defined(word).or_else(|| self.field_defined(word))
    }

    /// The representation an element read defines, where this plan reads one.
    fn element_defined(&self, word: ir::Value) -> Option<(ir::Value, Rep)> {
        match self.element_read? {
            ElementAt::Sealed(place)
            | ElementAt::Indexed(place)
            | ElementAt::Offset { element: place, .. }
            | ElementAt::Through { element: place, .. }
            | ElementAt::Stepped { element: place, .. } => Some((word, held_rep(place.held))),
            ElementAt::Optional { element, absent, .. } if absent.widens(element) => {
                Some((word, Rep::Optional))
            }
            ElementAt::Optional { element, absent, .. } if absent.boolean(element) => {
                Some((word, Rep::MaybeByte))
            }
            ElementAt::Optional {
                absent: Absent::UndefinedNumber,
                ..
            } => Some((word, Rep::MaybeNumber)),
            ElementAt::Optional { element: place, .. } => Some((word, held_rep(place.held))),
            ElementAt::Known(_, rep) => Some((word, rep)),
        }
    }

    /// The representation a field read defines, where this plan reads one.
    fn field_defined(&self, word: ir::Value) -> Option<(ir::Value, Rep)> {
        match self.field? {
            FieldAt::Sealed(place) => Some((word, held_rep(place.held))),
            FieldAt::Known(held) => Some(held.unwrap_or((word, Rep::Static))),
        }
    }
}
