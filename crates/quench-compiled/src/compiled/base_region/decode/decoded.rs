//! The decoded row: an operand (`Source`), a row's fields (`Decoded`) and the fold of a row's pair (`Folded`).

use super::*;
use crate::compiled::base_region::arg_facts::{ArgFacts, Forget, ReturnFact};
use quench_rows::effects::CallEffects;
use quench_edge::ShapeId;

/// An operand: a register of the activation or a constant `Value` word.
#[derive(Clone, Copy)]
pub enum Source {
    Register(Register),
    Constant(u64),
    /// A constant that is no Number: a tagged word (`undefined`, a boolean, `null`, a string or a
    /// BigInt the program holds) a row writes as it is, whose register is tagged whatever else holds.
    Value(u64),
}

/// The receiver a folded prototype-held read stands on (`Heap::Held`): the exact shape and the
/// prototype link the row proves of the receiver before it answers the value the holder held (the
/// row's `hole`), the holder's exact shape, whose values the code holds, and the `depth` prototypes
/// from the link the answer was read through, whose layouts it holds (Stable facts).
#[derive(Clone, Copy)]
pub struct Folded {
    pub shape: ShapeId,
    pub link: u32,
    pub holder: u32,
    pub depth: u8,
}

impl Folded {
    /// The chain the answer was read through (`StableFacts::chains`).
    pub fn chain(self) -> quench_runtime::code_dependencies::PrototypeChain {
        quench_runtime::code_dependencies::PrototypeChain {
            link: self.link,
            depth: self.depth,
        }
    }

    /// The row's receiver word: the shape, and the link above `HELD_LINK_AT` bits.
    pub fn word(self) -> u64 {
        u64::from(self.shape) | u64::from(self.link) << numeric::site_bits::HELD_LINK_AT
    }
}

/// A cache fact shared by all storage forms. Derive displacements only at provisioning.
#[derive(Clone, Copy)]
pub struct OwnSlot {
    pub shape: ShapeId,
    pub slot: u16,
}

impl OwnSlot {
    pub fn read_operands(self, object: u64, upper: u64) -> [u64; 5] {
        let offsets = quench_runtime::staged::object::SlotOffsets::of(self.slot);
        [object, upper, u64::from(self.shape), offsets.wide, offsets.packed]
    }

    pub fn flat_offset(self) -> u64 {
        quench_runtime::staged::object::SlotOffsets::of(self.slot).wide
    }
}

/// One receiver of a polymorphic named read, by its exact shape, and where the read finds its value: the receiver's own
/// slot (`Heap::IcGet`), the slot of its prototype of an exact shape (`Heap::IcGetHolder`), or the value the holder held
/// when the code was compiled (`Heap::Held`, under the holder's and the chain's dependencies).
#[derive(Clone, Copy)]
pub enum ReadArm {
    /// The same own slot in packed or wide storage.
    Own(OwnSlot),
    /// The slot at byte offset `offset` of the arena run of the prototype, of exact shape `holder`, of a receiver of
    /// shape `shape`.
    Holder {
        shape: ShapeId,
        holder: u32,
        offset: u64,
    },
    /// The value `value` the receiver `folded` stands on answers.
    Folded { folded: Folded, value: u64 },
}

impl ReadArm {
    /// The heap row that reads the arm.
    pub fn heap(self) -> Heap {
        match self {
            Self::Own(_) => Heap::IcGet,
            Self::Holder { .. } => Heap::IcGetHolder,
            Self::Folded { .. } => Heap::Held,
        }
    }

    /// The shape ids the arm's row embeds: the receiver's, and a slot holder's.
    pub fn shapes(self) -> impl Iterator<Item = ShapeId> {
        let (shape, holder) = match self {
            Self::Own(entry) => (entry.shape, None),
            Self::Holder { shape, holder, .. } => (shape, Some(ShapeId::from_raw(holder))),
            Self::Folded { folded, .. } => (folded.shape, None),
        };
        std::iter::once(shape).chain(holder)
    }

    /// The fold the arm answers by, if it does.
    pub fn folded(self) -> Option<Folded> {
        match self {
            Self::Folded { folded, .. } => Some(folded),
            Self::Own(_) | Self::Holder { .. } => None,
        }
    }
}

/// The receivers of a polymorphic named read (`Decoded::arms`), at most `MAX`.
#[derive(Clone, Copy)]
pub struct ReadArms {
    arms: [ReadArm; Self::MAX],
    len: u8,
}

impl ReadArms {
    /// The most receivers a read compares: the entries a site's cache holds.
    pub const MAX: usize = 4;
    /// The fewest receivers a polymorphic read compares: one receiver is a monomorphic read.
    const MIN: usize = 2;

    /// `arms` as a read's receivers: none where there are fewer than `MIN` or more than `MAX`.
    pub fn of(arms: &[ReadArm]) -> Option<Self> {
        (Self::MIN..=Self::MAX).contains(&arms.len()).then(|| {
            let mut all = [arms[0]; Self::MAX];
            all[..arms.len()].copy_from_slice(arms);
            Self {
                arms: all,
                len: arms.len() as u8,
            }
        })
    }

    pub fn as_slice(&self) -> &[ReadArm] {
        &self.arms[..usize::from(self.len)]
    }
}

/// An instruction as a row: its kind, destination, operands and branch target.
pub struct Decoded {
    pub kind: Kind,
    pub dst: Option<Register>,
    /// The registers a step writes beside its result: the `this` a name call defines beside its callee, a counted
    /// loop's window (`STEP_WRITES`). Each value is a tagged word the step made in its frame slot.
    pub also: Also,
    pub a: Option<Source>,
    pub b: Option<Source>,
    pub target: Option<u32>,
    /// A heap row (`base_rows`) in place of the numeric `kind`, with the array register a store
    /// writes through and the entry-record byte offset a field read loads.
    pub heap: Option<Heap>,
    pub base: Option<Register>,
    pub hole: u64,
    /// How an instruction no row takes runs (`steps`), in place of the numeric `kind`.
    pub step: Option<Step>,
    /// The instruction a helper step runs packed (`WideInstruction::words`), where a family covers its opcode
    /// and the helper table has the packed helper (`steps::packed_words`).
    pub packed: Option<[u64; 2]>,
    /// The atom a field store holds unnamed by method caches (`Known::stores`), a Stable fact.
    pub atom: Option<Atom>,
    /// The receiver a folded prototype-held read stands on, with its value in `hole`.
    pub folded: Option<Folded>,
    /// The receivers a polymorphic named read stands on (`fields::read_arms`), one row each (`ReadArm::heap`), tried in
    /// turn; the read leaves where none is the receiver's.
    pub arms: Option<ReadArms>,
    /// A named read of a class-typed parameter's prototype value (`declared::class_member_read`): a Linked held read
    /// that `proofs::prove` makes a constant load where the receiver's shape is proven at the row.
    pub class_read: bool,
    /// The recorded transition an add row runs (`adds`), with the form its storage takes and whether
    /// the receiver is the activation's `this`.
    pub add: Option<adds::Add>,
    /// A `ToNumeric` copy: its operand is no Number until the row proves it (a loop's entry guards
    /// prove the registers it names; a function's registers are not proved).
    pub checked: bool,
    /// The instruction carried the return flag: the activation completes with the result the row
    /// writes (`steps::completing`), so control reaches nothing after it.
    pub completes: bool,
    /// The constructor an `instanceof` fast arm stands on, with what the VM proved of it (`Known::instanceofs`): its
    /// identity is the row's `hole`, which the constructor register must hold, and the prototype link the walk looks for
    /// is the fact's, a Stable fact the code depends on (`held_instanceofs`).
    pub instanceof: Option<(Value, InstanceofFact)>,
    /// The global object's slot the row holds under the object's layout and the slot's observed type
    /// (`globals`): Stable facts the code takes.
    pub global: Option<Access>,
    /// The global lexical binding's word the row reads or stores live (`globals`), at the address in `hole`, under the global
    /// object's layout: a Stable fact the code takes.
    pub lexical: Option<LexicalSlot>,
    /// The observed type of the own slot a field store writes, where its site proves one own load
    /// (`NativeFieldLoad::ty`).
    pub slot: Option<quench_runtime::typed_ir::Type>,
    /// The site's own slot, tried before the general site row.
    pub ic: Option<OwnSlot>,
    /// The step a store row's instruction runs as where the row declines its operand (`declines`):
    /// the instruction's own (`steps::lowering`).
    pub declined: Option<Step>,
    /// The exact shape of the holder whose own native function the row stands on (`math_call`'s
    /// identity guard): a Stable fact the code takes (`held_holders`), so the function's identity is
    /// not recycled while the code runs.
    pub holder: Option<u32>,
    /// The slot type the fact store proves of a site read's one own flat entry (`decode::fields::cached_read`): a
    /// Number type or the direct-object family, which the code holds as a dependency (`held_slot_types`), and a
    /// widening of the slot retires it over. A Number read's inline-cache row then delivers the word to a pinned
    /// double with no tag test (`plan::ic_plan`); an object read's destination is a direct object after it
    /// (`proofs::typed_object`). Kept only where that row runs (`repr::keep_typed_reads`).
    pub typed: Option<quench_runtime::code_dependencies::SlotDependency>,
    /// The layout hint a site read's own flat load names for its receiver (`NativeFieldLoad::formed`): a receiver proved of
    /// that layout is flat, so the access needs no compare of its form. Where there is no hint, `proofs::flat_layout` takes
    /// any proved arena layout of the read's shape.
    pub formed: Option<u32>,
    /// The Stable cell of the global member the row folds (`GlobalRead::NativeMember`'s `cell`, or a held object's read): its fact is
    /// subscribed by the body (`Stitched::push`), and its realm proved once (`globals::held_realm`).
    pub cell: Option<quench_runtime::vm::global_facts::StableCell>,
    /// Every path proves the inline-cache access's receiver of its entry's shape (`proofs::prove`): the row
    /// reads or writes the slot with no guard.
    pub proven: bool,
    /// Where `proven`, the receiver's proved layout is `formed` (`proofs::prove`): the row's slot is the arena run's,
    /// with no compare of the auxiliary word (`Heap::IcKnownGetFlat`, `Heap::IcKnownSetFlat`).
    pub flat: bool,
    /// Some receiver proof reaches the row (`proofs::prove`), which a later row may stand on: the code
    /// is not resumed here.
    pub relies: bool,
    /// A proven store whose run-level stores test the region's entry made, and no call since (`proofs::prove`): the row
    /// tests nothing of its own (`Heap::IcKnownSet`'s `admitted`), or the test `recheck` makes before it.
    pub admitted: bool,
    /// A proven store a call cleared the run-level stores test for, which re-reads the run's stores word
    /// before it (`Heap::Stores`, a mid-body guard), so the stores after it are admitted (`proofs::prove`).
    pub recheck: bool,
    /// A generic `Binary` (its operator is data, so its step helper runs any operands): a numeric row whose site is a
    /// string `+` (`Variant::Concat`) keeps the region running through that helper as its miss (`plan::concat_run`).
    pub generic: bool,
    /// Operand a's frame slot holds an int32 on every path into this row (`numbers::proven_int_operands`).
    pub int_a: bool,
    /// Operand b's frame slot holds an int32 on every path into this row (`numbers::proven_int_operands`).
    pub int_b: bool,
    /// The typed helper that makes its instruction's step where one does, in place of the general step, for its helper
    /// row and slow arm (`steps::step_helper`): the owner step of a local, capture or name access (`LaneHelper::OwnerStep`),
    /// a constant's load (`LaneHelper::ConstantStep`), an operator or comparison over registers and constants (`LaneHelper::ValueStep`).
    pub own_step: Option<crate::compiled::LaneHelper>,
    /// The facts a call row proves of its arguments (`ArgFacts::of_call`, settled by `proofs::prove`): the key its callee's
    /// variant is selected by. `UNKNOWN` on every other row.
    pub arg_facts: ArgFacts,
    /// What the call row's callee may do to the proofs a caller holds (`Callees::call_effects`). `UNKNOWN` on every
    /// other row, which runs no call.
    pub call: CallEffects,
    /// What the call row's callees' bodies prove of the value the call returns (`Callees::call_returns`): the destination of
    /// the call takes it as its proof (`proofs::returns::called`). `UNKNOWN` on every other row.
    pub returns: quench_facts::call_facts::ReturnFact,
    /// The frame facts a leave at this row holds before it (`proofs::keys::frame_facts`); `None` where no path reaches
    /// the row.
    pub leave: Option<quench_runtime::vm::engine_types::FrameFacts>,
}

impl Decoded {
    /// The row with no operand, fact or flag set: the base each constructor fills in.
    const UNRECORDED: Self = Self {
        kind: Kind::Move,
        dst: None,
        also: [None; STEP_WRITES - 1],
        a: None,
        b: None,
        target: None,
        heap: None,
        base: None,
        hole: 0,
        atom: None,
        folded: None,
        arms: None,
        class_read: false,
        step: None,
        packed: None,
        checked: false,
        completes: false,
        instanceof: None,
        global: None,
        lexical: None,
        add: None,
        slot: None,
        ic: None,
        declined: None,
        holder: None,
        typed: None,
        formed: None,
        cell: None,
        proven: false,
        flat: false,
        relies: false,
        admitted: false,
        recheck: false,
        generic: false,
        int_a: false,
        int_b: false,
        own_step: None,
        arg_facts: ArgFacts::forget(Forget::Unsettled),
        call: CallEffects::UNKNOWN,
        returns: ReturnFact::forget(Forget::NotACall),
        leave: None,
    };

    pub fn number(
        kind: Kind,
        dst: Option<Register>,
        a: Option<Source>,
        b: Option<Source>,
        target: Option<u32>,
    ) -> Self {
        Self {
            kind,
            dst,
            a,
            b,
            target,
            ..Self::UNRECORDED
        }
    }

    pub fn heap(
        heap: Heap,
        dst: Option<Register>,
        a: Option<Source>,
        b: Option<Source>,
    ) -> Self {
        Self {
            heap: Some(heap),
            ..Self::number(Kind::Move, dst, a, b, None)
        }
    }

    pub fn step(step: Step, dst: Option<Register>) -> Self {
        Self {
            step: Some(step),
            ..Self::number(Kind::Move, dst, None, None, None)
        }
    }


    /// The observed type of the slot a store row writes in place: a global object's slot or a field's.
    pub fn stored_slot_type(&self) -> Option<quench_runtime::typed_ir::Type> {
        match self.heap {
            Some(Heap::GlobalStore) => self.global.map(|access| access.slot.ty),
            Some(Heap::SiteStore | Heap::ThisStore) => self.slot,
            _ => None,
        }
    }

    /// How the store row writes its operand in `place` to its slot (`StoreAdmission::of`): straight, where
    /// the place's type is the slot's observed type; once its frame word is an int32, for a field
    /// store of a frame slot whose type holds int32 (`StoreAdmission::Int32`); else not at all, as a wider
    /// value would widen the observation, which the VM must notice.
    fn store_admission(&self, place: Place) -> Option<StoreAdmission> {
        let admission = StoreAdmission::of(self.stored_slot_type()?, value_fact(place))?;
        let tested =
            place == Place::Mem && matches!(self.heap, Some(Heap::SiteStore | Heap::ThisStore));
        match admission {
            StoreAdmission::Proven => Some(admission),
            StoreAdmission::Int32 if tested => Some(admission),
            _ => None,
        }
    }

    /// What a tested store (`store_admission` of a frame word) admits besides an int32: a double, where
    /// the slot's observed type holds Number, so the store widens no observation and logs nothing.
    pub fn admitted_tags(&self) -> u64 {
        if self
            .stored_slot_type()
            .is_some_and(|ty| quench_runtime::typed_ir::Type::NUMBER.is_subtype(ty))
        {
            numeric::site_bits::STORE_ADMITS_DOUBLES
        } else {
            numeric::site_bits::STORE_ADMITS_INT32
        }
    }

    /// The step a store row runs as where it cannot write its operand in `place` (`store_admission`): the
    /// instruction's own.
    pub fn declines(&self, place: Place) -> Option<Step> {
        self.stored_slot_type()
            .filter(|_| self.store_admission(place).is_none())
            .and(self.declined)
    }

    /// Whether the store row writes its operand in `place` through the store gate.
    ///
    /// Invariant: an ungated row writes with no slot-type join, so it is chosen only where the plan
    /// proved the slot's observed type admits every value the row can write (`store_admission`: the place's
    /// type is the slot's, or the slot's int32 type holds the frame word once tested), and the value
    /// needs no barrier log (immediate, or the tested int32). Every other store, including an
    /// immediate (`Place::Const`, `Place::PinF`, a pinned int32) into a slot whose type the site does
    /// not prove (no single own load, `Decoded::slot` `None`) or does not admit, is gated: the gate
    /// refuses every store while slot types are tracked, so the interpreter's store joins the type.
    /// Slot types only widen, so an admission proved here stays true while the code runs.
    pub fn gated(&self, place: Place) -> bool {
        match self.store_admission(place) {
            None => true,
            Some(admission) => {
                admission == StoreAdmission::Proven
                    && !value_fact(place).is_subtype(quench_runtime::typed_ir::Type::IMMEDIATE)
            }
        }
    }

    /// The folds the row answers by: its own (`folded`) and its arms' (`ReadArm::Folded`), whose holders and chains the
    /// code holds (`sites::held_holders`, `sites::held_chains`).
    pub fn folds(&self) -> impl Iterator<Item = Folded> + '_ {
        let arms = self.arms.iter().flat_map(|arms| arms.as_slice());
        self.folded.into_iter().chain(arms.filter_map(|arm| arm.folded()))
    }

    /// Whether the row makes a call or a step the interpreter's operation runs, either of which may
    /// run guest code that changes a Stable fact.
    pub fn makes_calls(&self) -> bool {
        matches!(self.step, Some(Step::Call(_))) || self.step.is_some_and(Step::runs_helper)
    }

    /// Whether the plan gives the row an inline-cache row ahead of its site row (`plan::ic_plan`): a site read or store
    /// with a cache entry, naming no second register and not completing. The proofs and the plan both ask this, so the
    /// inline-cache row is taken exactly where the proofs credit its hit.
    pub fn takes_ic_row(&self) -> bool {
        self.ic.is_some()
            && matches!(self.heap, Some(Heap::Site | Heap::SiteStore))
            && !self.writes_also()
            && !self.completes
    }

    /// The registers the row names.
    pub fn registers(&self) -> impl Iterator<Item = Register> {
        [self.a.and_then(register_of), self.b.and_then(register_of), self.base]
            .into_iter()
            .chain(self.writes())
            .flatten()
    }

    /// The registers the row writes, its result first, each in its place (`STEP_WRITES`).
    pub fn writes(&self) -> [Option<Register>; STEP_WRITES] {
        std::array::from_fn(|index| index.checked_sub(1).map_or(self.dst, |also| self.also[also]))
    }

    /// The registers the row writes.
    pub fn written(&self) -> impl Iterator<Item = Register> {
        self.writes().into_iter().flatten()
    }

    /// The `also` of a step that writes at most `register` beside its result.
    pub fn also_one(register: Option<Register>) -> Also {
        std::array::from_fn(|index| register.filter(|_| index == 0))
    }

    /// Whether the row writes a register beside its result.
    pub fn writes_also(&self) -> bool {
        self.also.iter().any(Option::is_some)
    }
}

/// The registers a step writes beside its result (`Decoded::also`).
pub type Also = [Option<Register>; STEP_WRITES - 1];
