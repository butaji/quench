use crate::bytecode::{Atom, Register};
use super::*;
use crate::Value;
use crate::staged::{Bound, Callee, Concrete, Edge, Identity, Receiver};
use crate::staged::test_frame::RETURNED;
mod direct_calls;
mod native_and_bound_calls;

const RECEIVER: Receiver = Receiver::Register(Register::from_raw(1));

pub(super) const IDENTITY: u64 = 0x1000;
pub(super) const GLOBAL: u64 = 0x2000;

/// A frame over plain memory: a register file, one stack of words, the activation's `this`, the
/// call records of a method site, and a callee that returns what the call entered it with.
pub(super) struct Probe {
    pub(super) file: [u64; 8],
    pub(super) stack: [u64; 8],
    pub(super) entry: CallEntry,
    pub(super) this: u64,
    pub(super) records: Option<Vec<Register>>,
    /// The method the receiver's property rows load, and what they were asked for.
    pub(super) method: Option<u64>,
    pub(super) loaded: Option<(u64, u32, u32)>,
    /// The word a `this` field path reads.
    pub(super) field: Option<u64>,
    /// The words of a plan's constant list, and what a native was entered with.
    pub(super) constants: Vec<u64>,
    pub(super) natives: Vec<(NativeId, u64, Vec<u64>)>,
    pub(super) native_status: u32,
    pub(super) linked: bool,
    pub(super) entered: Vec<u64>,
    pub(super) helper: Option<u64>,
    pub(super) settled: Option<u64>,
    pub(super) returned: Option<u64>,
}

impl Probe {
    pub(super) fn new(entry: CallEntry) -> Self {
        Self {
            file: [0; 8],
            stack: [0; 8],
            entry,
            this: Value::DELETED.to_bits(),
            records: None,
            method: None,
            loaded: None,
            field: None,
            constants: Vec::new(),
            natives: Vec::new(),
            native_status: RETURNED,
            linked: false,
            entered: Vec::new(),
            helper: None,
            settled: None,
            returned: None,
        }
    }
}

impl Frame<Concrete> for Probe {
    type Fact = ();
    type Control = Edge;
    fn fact(&self, _register: Register) {}
    fn read(&mut self, _stage: &mut Concrete, register: Register) -> u64 {
        self.file[register.index()]
    }
    fn write(&mut self, _stage: &mut Concrete, register: Register, value: u64, _fact: ()) {
        self.file[register.index()] = value;
    }
    fn this(&mut self, _stage: &mut Concrete) -> u64 {
        self.this
    }
    fn define_this(&mut self, _stage: &mut Concrete, _destination: Register, _this: u64) {}
    fn constant(&mut self, _stage: &mut Concrete, constant: crate::staged::Constant) -> (u64, ()) {
        (constant.value.to_bits(), ())
    }
    fn truthiness(&mut self, _stage: &mut Concrete, _register: Register) -> Option<bool> {
        None
    }
    fn branch(&mut self, _stage: &mut Concrete, _condition: bool) -> Edge {
        Edge::Following
    }
    fn jump(&mut self, _stage: &mut Concrete) -> Edge {
        Edge::Target
    }
    fn boolean(&mut self, _stage: &mut Concrete, condition: bool) -> (u64, ()) {
        (Value::boolean(condition).to_bits(), ())
    }
    fn ret(&mut self, stage: &mut Concrete, register: Register) -> Option<Edge> {
        self.returned = Some(self.read(stage, register));
        Some(Edge::Target)
    }
}

impl PropertyFrame<Concrete> for Probe {
    type Plans = NoPlans;
    fn plans(&self) -> NoPlans {
        NoPlans
    }
    fn hoisted(&mut self, _stage: &mut Concrete, _lookup: FieldLookup) -> Option<u64> {
        self.field
    }
}

impl CallFrame<Concrete> for Probe {
    fn call_entry(&self, _site: &Invocation) -> CallEntry {
        self.entry
    }
    fn call_registers(&mut self, _stage: &mut Concrete) -> Option<u64> {
        Some(self.file.as_ptr() as u64)
    }
    fn call_list(&self, list: RegisterList) -> Option<&[Register]> {
        self.records
            .as_deref()
            .map(|records| list.registers(records))
    }
    fn call_constants(&self, list: WordList) -> Option<&[u64]> {
        Some(list.words(&self.constants))
    }
    fn call_link(&mut self, _stage: &mut Concrete, _miss: ()) -> Option<()> {
        self.linked = true;
        Some(())
    }
    fn call_native(
        &mut self,
        _stage: &mut Concrete,
        native: NativeId,
        this: u64,
        (arguments, count): (u64, u16),
        _miss: (),
    ) -> Option<Entered<u64, ()>> {
        // SAFETY: the arguments are `count` words of the probe's own file or stack.
        let passed =
            unsafe { std::slice::from_raw_parts(arguments as *const u64, usize::from(count)) }
                .to_vec();
        self.natives.push((native, this, passed));
        Some(Entered {
            status: u64::from(self.native_status),
            word: Value::integer(55).to_bits(),
            unfinished: (),
        })
    }
    fn call_result(&mut self, _stage: &mut Concrete, _site: &Invocation, value: u64) -> Option<()> {
        self.settled = Some(value);
        Some(())
    }
    fn call_method(
        &mut self,
        _stage: &mut Concrete,
        receiver: u64,
        atom: Atom,
        site: u32,
        _miss: (),
    ) -> Option<u64> {
        self.loaded = Some((receiver, atom, site));
        self.method
    }
    fn call_receiver(&mut self, _stage: &mut Concrete, _constructor: u64) -> Option<u64> {
        Some(Value::integer(77).to_bits())
    }
    fn call_room(&mut self, _stage: &mut Concrete, _miss: ()) -> Option<Room<u64>> {
        let top = self.stack.as_mut_ptr() as u64;
        Some(Room {
            cell: 0,
            top,
            next: top,
            shadow: 0,
        })
    }
    fn call_enter(
        &mut self,
        _stage: &mut Concrete,
        this: u64,
        _room: Room<u64>,
    ) -> Option<Entered<u64, ()>> {
        self.entered = self.stack[..3].to_vec();
        Some(Entered {
            status: u64::from(RETURNED),
            word: this,
            unfinished: (),
        })
    }
    fn call_settle(
        &mut self,
        _stage: &mut Concrete,
        _site: &Invocation,
        _entered: Entered<u64, ()>,
        _room: Room<u64>,
        value: u64,
    ) -> Option<()> {
        self.settled = Some(value);
        Some(())
    }
    fn call_helper(
        &mut self,
        _stage: &mut Concrete,
        _site: &Invocation,
        direct: Option<u64>,
    ) -> Option<u64> {
        direct.or_else(|| {
            self.helper = Some(1);
            Some(0)
        })
    }
}

pub(super) fn plan(kind: CalleeKind, sloppy: Option<u64>) -> CallEntry {
    CallEntry::Direct(DirectPlan {
        kind,
        identity: Identity::Guarded(IDENTITY),
        sloppy,
        registers: 3,
        returned: RETURNED,
        bound: None,
    })
}

pub(super) fn site(receiver: Receiver) -> Invocation {
    Invocation {
        callee: Callee::Register(Register::from_raw(0)),
        receiver,
        arguments: Arguments::Window { first: Register::from_raw(2), count: 2 },
        result: Register::from_raw(7),
        returns: false,
        forwards: false,
    }
}

pub(super) fn call(probe: &mut Probe, site: Invocation) -> Option<u64> {
    match invoke(&mut Concrete::new(), probe, (), site) {
        Step::Value(word) => Some(word),
        _ => None,
    }
}

fn folded(sloppy: Option<u64>) -> CallEntry {
    CallEntry::Direct(DirectPlan {
        kind: CalleeKind::Script,
        identity: Identity::Folded(IDENTITY),
        sloppy,
        registers: 3,
        returned: RETURNED,
        bound: None,
    })
}

pub fn listed(receiver: Receiver) -> Invocation {
    Invocation {
        callee: Callee::Method { atom: Atom::from_raw(8), site: 2 },
        receiver,
        arguments: Arguments::List(RegisterList { start: 1, count: 2 }),
        ..site(receiver)
    }
}

const NATIVE: NativeId = NativeId {
    index: 5,
    beside: false,
};

fn native(beside: bool, bound: Option<Bound>) -> CallEntry {
    CallEntry::Direct(DirectPlan {
        kind: CalleeKind::Native(NativeId { beside, ..NATIVE }),
        identity: Identity::Guarded(IDENTITY),
        sloppy: None,
        registers: 0,
        returned: RETURNED,
        bound,
    })
}
