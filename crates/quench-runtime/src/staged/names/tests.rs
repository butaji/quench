//! The name, environment and iteration rows on the interpreter's stage (`Concrete`).
use crate::Value;
use crate::bytecode::{Op, Operand, Register, WideInstruction};
use crate::heap::EnvironmentSlots;
use crate::staged::Operation as Row;
use crate::staged::{
    ArithFrame, Concrete, Constant, Edge, EnvironmentFrame, Frame, GatheredCall, GeneralBinary,
    GlobalBinding, GlobalFrame, GlobalName, LocalStep, NoPlans, NumericFrame, Operation,
    PropertyFrame, Protocol, Step, step,
};
use crate::typed_ir::Type;
mod environment_and_calls;
mod name_reads;

/// A register file whose callouts record what they are asked, or decline when `declines`.
#[derive(Default)]
struct Probe {
    registers: Vec<u64>,
    declines: bool,
    storage: Option<u64>,
    environment_writes: Vec<(u16, u64)>,
    keys: Vec<u64>,
    /// The binary operators the frame was asked for (`NumericFrame::general_binary`).
    binaries: Vec<GeneralBinary>,
    /// The registers whose property key the frame was asked for (`Frame::property_key`).
    property_keys: Vec<Register>,
    protocols: Vec<(Protocol, [Option<Register>; 2])>,
    global_names: Vec<(GlobalName, Option<Register>)>,
    local_steps: Vec<(LocalStep, Option<Register>)>,
    gathered_calls: Vec<GatheredCall>,
    deletes: Vec<(Register, Register, bool)>,
    global_writes: Vec<(u32, u16, u64, bool)>,
    /// The immutable global a read of this frame resolves, if any.
    constant: Option<Value>,
    /// The value a dependency holds for the global a read of this frame resolves, if any.
    held: Option<Value>,
    /// The value the frame's own read of the global answers, if it does.
    read: Option<Value>,
}

impl Probe {
    fn new(registers: usize) -> Self {
        Self {
            registers: vec![0; registers],
            ..Self::default()
        }
    }
    fn answers(&self) -> bool {
        !self.declines
    }
}

impl Frame<Concrete> for Probe {
    type Fact = ();
    type Control = Edge;
    fn fact(&self, _register: Register) {}
    fn read(&mut self, _stage: &mut Concrete, register: Register) -> u64 {
        self.registers[usize::from(register)]
    }
    fn write(&mut self, _stage: &mut Concrete, register: Register, value: u64, _fact: ()) {
        self.registers[usize::from(register)] = value;
    }
    fn this(&mut self, _stage: &mut Concrete) -> u64 {
        Value::DELETED.to_bits()
    }
    fn define_this(&mut self, _stage: &mut Concrete, destination: Register, this: u64) {
        self.registers[usize::from(destination)] = this;
    }
    fn constant(&mut self, _stage: &mut Concrete, constant: Constant) -> (u64, ()) {
        (constant.value.to_bits(), ())
    }
    fn truthiness(&mut self, _stage: &mut Concrete, _register: Register) -> Option<bool> {
        None
    }
    fn branch(&mut self, _stage: &mut Concrete, condition: bool) -> Edge {
        if condition {
            Edge::Target
        } else {
            Edge::Following
        }
    }
    fn jump(&mut self, _stage: &mut Concrete) -> Edge {
        Edge::Target
    }
    fn boolean(&mut self, _stage: &mut Concrete, condition: bool) -> (u64, ()) {
        (Value::boolean(condition).to_bits(), ())
    }
}

impl crate::staged::HostStepFrame<Concrete> for Probe {
    fn protocol(
        &mut self,
        _stage: &mut Concrete,
        step: Protocol,
        operands: [Option<Register>; 2],
    ) -> Option<(u64, ())> {
        if !self.answers() {
            return None;
        }
        self.protocols.push((step, operands));
        Some((Value::number(9.0).to_bits(), ()))
    }
    fn global_name(
        &mut self,
        _stage: &mut Concrete,
        name: GlobalName,
        source: Option<Register>,
    ) -> Option<(u64, ())> {
        if !self.answers() {
            return None;
        }
        self.global_names.push((name, source));
        Some((Value::number(9.0).to_bits(), ()))
    }
    fn local_step(
        &mut self,
        _stage: &mut Concrete,
        step: LocalStep,
        operand: Option<Register>,
    ) -> Option<(u64, ())> {
        if !self.answers() {
            return None;
        }
        self.local_steps.push((step, operand));
        Some((Value::number(9.0).to_bits(), ()))
    }
    fn gathered_call(&mut self, _stage: &mut Concrete, call: GatheredCall) -> Option<(u64, ())> {
        if !self.answers() {
            return None;
        }
        self.gathered_calls.push(call);
        Some((Value::number(9.0).to_bits(), ()))
    }
    fn delete_reference(
        &mut self,
        _stage: &mut Concrete,
        base: Register,
        key: Register,
        strict: bool,
    ) -> Option<(u64, ())> {
        if !self.answers() {
            return None;
        }
        self.deletes.push((base, key, strict));
        Some((Value::number(9.0).to_bits(), ()))
    }
    fn for_in_next(&mut self, _stage: &mut Concrete, _state: Register) -> Option<(u64, ())> {
        if !self.answers() {
            return None;
        }
        Some((self.keys.pop().unwrap_or(Value::DELETED.to_bits()), ()))
    }
    fn property_key(&mut self, _stage: &mut Concrete, source: Register) -> Option<(u64, ())> {
        if !self.answers() {
            return None;
        }
        self.property_keys.push(source);
        Some((Value::number(9.0).to_bits(), ()))
    }
}

impl EnvironmentFrame<Concrete> for Probe {
    fn environment(&mut self, _stage: &mut Concrete) -> Option<(u64, ())> {
        self.storage.map(|storage| (storage, ()))
    }

    fn environment_write(
        &mut self,
        _stage: &mut Concrete,
        slot: u16,
        value: u64,
        _initialize: bool,
    ) -> Option<()> {
        self.answers()
            .then(|| self.environment_writes.push((slot, value)))
    }

    fn arguments_length(&mut self, _stage: &mut Concrete, slot: u16) -> Option<(u64, ())> {
        (self.answers() && slot == 1).then(|| (Value::integer(3).to_bits(), ()))
    }
}

impl GlobalFrame<Concrete> for Probe {
    fn global_binding(&mut self, _proof: ()) -> GlobalBinding {
        match (self.constant, self.held) {
            (Some(value), _) => GlobalBinding::Constant(value),
            (None, Some(value)) => GlobalBinding::Held {
                value,
                ty: Type::ANY,
            },
            (None, None) => GlobalBinding::Dynamic,
        }
    }
    fn global_held(
        &mut self,
        _stage: &mut Concrete,
        destination: Register,
        value: Value,
        _ty: Type,
    ) -> Option<()> {
        self.registers[usize::from(destination)] = value.to_bits();
        Some(())
    }
    fn global_read(
        &mut self,
        _stage: &mut Concrete,
        destination: Register,
        _atom: u32,
        _site: u16,
        _ty: Type,
        _proof: (),
    ) -> Option<()> {
        self.read
            .map(|value| self.registers[usize::from(destination)] = value.to_bits())
    }
    fn global_constant(
        &mut self,
        _stage: &mut Concrete,
        destination: Register,
        value: Value,
    ) -> Option<()> {
        self.registers[usize::from(destination)] = value.to_bits();
        Some(())
    }
    fn global_write(
        &mut self,
        _stage: &mut Concrete,
        _source: Register,
        atom: u32,
        site: u16,
        value: u64,
        initialize: bool,
    ) -> Option<()> {
        self.answers()
            .then(|| self.global_writes.push((atom, site, value, initialize)))
    }
    fn global_typeof(
        &mut self,
        _stage: &mut Concrete,
        destination: Register,
        _atom: u32,
        _site: u16,
    ) -> Option<()> {
        self.answers()
            .then(|| self.registers[usize::from(destination)] = Value::number(1.0).to_bits())
    }
}

impl crate::staged::ElementFrame<Concrete> for Probe {}

impl PropertyFrame<Concrete> for Probe {
    type Plans = NoPlans;

    fn plans(&self) -> NoPlans {
        NoPlans
    }
}

impl crate::staged::CallFrame<Concrete> for Probe {}

impl crate::staged::AllocationFrame<Concrete> for Probe {}

impl ArithFrame<Concrete> for Probe {
    fn general_binary(&mut self, _stage: &mut Concrete, binary: GeneralBinary) -> Option<(u64, ())> {
        if !self.answers() {
            return None;
        }
        self.binaries.push(binary);
        Some((Value::number(9.0).to_bits(), ()))
    }
    fn int_operand(
        &mut self,
        _stage: &mut Concrete,
        _operand: Operand,
        _miss: (),
    ) -> Option<crate::staged::Int32<u64>> {
        unreachable!("no numeric row")
    }
    fn number_operand(
        &mut self,
        _stage: &mut Concrete,
        _operand: Operand,
        _miss: (),
    ) -> Option<crate::staged::Float64<u64>> {
        unreachable!("no numeric row")
    }
    fn prove_number(
        &mut self,
        _stage: &mut Concrete,
        _register: Register,
        _miss: (),
    ) -> Option<()> {
        None
    }
    fn miss(&self) {}
    fn int_fact(&self) {}
    fn number_fact(&self) {}
}

impl NumericFrame<Concrete> for Probe {}

fn run(frame: &mut Probe, operation: Row<u64, ()>) -> Step<u64, Edge> {
    step(&mut Concrete::new(std::ptr::null()), frame, operation)
}
