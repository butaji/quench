//! The host and edge calls of a function's rows: a string operand's value, the host values the build holds whole,
//! and the calls the support object's edges serve (`Edge`).
use super::super::homes;
use super::super::module::Edge;
use super::{Definer, solved};
use quench_layers::engine::closed::Rep;
use quench_layers::engine::closed_code::{self as code, ir, ir::types};
use quench_layers::engine::NATIVE_DATA_NAMESPACE;
use quench_runtime::bytecode::{Operand, Register, WideInstruction, falls_into_next};
use quench_runtime::staged::abstract_frame::AbstractFrame;
use quench_runtime::staged::{self, Callee, DecodeContext};

impl Definer<'_, '_, '_> {
    /// The instruction at `pc` where it reads the host or the image's data, realized by the support object's edges
    /// (`Edge`): a string constant's string value, `argv.length`, `argv[key]`, and a host object's own host objects,
    /// which the build holds. `None` for any other instruction, which its row realizes.
    pub(super) fn edge_step(
        &mut self,
        pc: usize,
        instruction: WideInstruction,
        before: &AbstractFrame,
    ) -> Result<Option<bool>, String> {
        use quench_runtime::bytecode::{Decoder, FieldLookup, ImmediateRole};
        use quench_runtime::staged::abstract_host::HostObject;
        let Some(destination) = instruction.defined_register() else {
            return Ok(None);
        };
        let words = self.signature.reps[usize::from(destination)].keeps(Rep::Word);
        let falls = falls_into_next(pc, instruction);
        if words
            && instruction.op().immediate_role() == ImmediateRole::ConstantIndex
        {
            let Some(data) = self.module.string_data(instruction.constant_index()) else {
                return Ok(None);
            };
            let value = self.data_address(data);
            self.write(destination, value, Rep::Word, before)?;
            return Ok(Some(falls));
        }
        let base_of = |register: Register| {
            homes::host(&*self.module.stage(), before.slots[usize::from(register)])
        };
        let (host, read) = if instruction.op().immediate_role() == ImmediateRole::FieldLookup {
            match instruction.field_lookup() {
                Some(FieldLookup::Atom { atom, base, .. }) if base.register_index().is_some() => {
                    let host = base.register_index().and_then(base_of);
                    let name = self
                        .module
                        .program
                        .atoms
                        .get(atom as usize)
                        .map(|name| name.to_string());
                    (host, name)
                }
                _ => (None, None),
            }
        } else if instruction.op().staged() == Some(Decoder::Element) {
            let host = instruction.operand_b().register_index().and_then(base_of);
            (host, None)
        } else {
            (None, None)
        };
        let Some(host) = host else {
            return Ok(None);
        };
        // What the read defines, as the solve holds it where the next instruction starts.
        let defined = solved(self.module, self.index)?
            .before
            .get(pc + 1)
            .cloned()
            .flatten()
            .map(|after| after.slots[usize::from(destination)]);
        let rep = match defined {
            Some(slot) => homes::rep_of(&*self.module.stage(), slot)?,
            None => None,
        };
        match (host, read.as_deref(), rep) {
            (_, _, Some(Rep::Static)) => Ok(Some(falls)),
            (HostObject::Arguments, Some("length"), Some(_)) => {
                let count = self.edge(Edge::ArgumentCount, &[])[0];
                self.write(destination, count, Rep::Int32, before)?;
                Ok(Some(falls))
            }
            (HostObject::Arguments, None, Some(Rep::Word)) => {
                let key = self.operand(instruction.operand_c(), Rep::Float64, before)?;
                let string = self.edge(Edge::ArgumentString, &[key])[0];
                self.write(destination, string, Rep::Word, before)?;
                Ok(Some(falls))
            }
            (host, read, rep) => Err(format!("a read of host {host:?} ({read:?}) into a {rep:?}")),
        }
    }

    /// The value a string operator's row takes from its frame (`ClosedPlans::host`), which the support object
    /// computes at the edge: `+string`'s Number, and a concatenation's string value, built of its operands' texts.
    /// `None` where no operand is a string.
    pub(super) fn string_operator(
        &mut self,
        instruction: WideInstruction,
        before: &AbstractFrame,
    ) -> Result<Option<(ir::Value, Rep)>, String> {
        use quench_runtime::bytecode::ImmediateRole;
        use quench_runtime::vm::operations::{binary_operator, unary_operator};
        let role = instruction.op().immediate_role();
        let stringy = |definer: &Self, operand: Operand| match operand.register_index() {
            Some(register) => {
                definer.signature.reps[usize::from(register)].at(before.slots[usize::from(register)]) == Some(Rep::Word)
            }
            None => constant_of(operand).is_some_and(|index| {
                matches!(
                    definer.module.program.constants.get(index),
                    Some(quench_runtime::bytecode::Constant::String(_))
                )
            }),
        };
        if role == ImmediateRole::UnaryOperator
            && instruction.unary_operator() == unary_operator::UnaryPlus
            && stringy(self, instruction.operand_b())
        {
            let string = self.string_operand(instruction.operand_b(), before)?;
            let number = self.edge(Edge::StringNumber, &[string])[0];
            return Ok(Some((number, Rep::Float64)));
        }
        let concatenates = role == ImmediateRole::BinaryOperator
            && instruction.binary_operator() == binary_operator::Addition
            && (stringy(self, instruction.operand_b()) || stringy(self, instruction.operand_c()));
        if !concatenates {
            return Ok(None);
        }
        self.edge(Edge::TextBegin, &[]);
        for operand in [instruction.operand_b(), instruction.operand_c()] {
            match stringy(self, operand) {
                true => {
                    let string = self.string_operand(operand, before)?;
                    self.edge(Edge::TextString, &[string]);
                }
                false => {
                    let number = self.operand(operand, Rep::Float64, before)?;
                    self.edge(Edge::TextNumber, &[number]);
                }
            }
        }
        let string = self.edge(Edge::TextValue, &[])[0];
        Ok(Some((string, Rep::Word)))
    }

    /// A string operand's string value word: its register's, or a string constant's data.
    pub(super) fn string_operand(
        &mut self,
        operand: Operand,
        before: &AbstractFrame,
    ) -> Result<ir::Value, String> {
        if let Some(index) = constant_of(operand) {
            let data = self
                .module
                .string_data(index)
                .ok_or("a constant operand that is no string")?;
            return Ok(self.data_address(data));
        }
        self.operand(operand, Rep::Word, before)
    }

    /// The address of the image's data `data`.
    pub(super) fn data_address(&mut self, data: u32) -> ir::Value {
        let name = self
            .builder
            .func
            .declare_imported_user_function(ir::UserExternalName::new(NATIVE_DATA_NAMESPACE, data));
        let symbol = self
            .builder
            .func
            .create_global_value(ir::GlobalValueData::Symbol {
                name: ir::ExternalName::user(name),
                offset: ir::Imm64::new(0),
                colocated: true,
                tls: false,
            });
        code::data_address(self.builder, types::I64, symbol)
    }

    /// A call of a host function the build holds whole: `console.log` of Numbers, one line.
    pub(super) fn host_call(
        &mut self,
        path: &[String],
        arguments: &[Register],
        before: &quench_runtime::staged::abstract_frame::AbstractFrame,
    ) -> Result<bool, String> {
        if path != ["console", "log"] {
            return Err(format!("host function {}", path.join(".")));
        }
        for (at, &argument) in arguments.iter().enumerate() {
            if at > 0 {
                self.edge(Edge::LineSpace, &[]);
            }
            let rep = self.signature.reps[usize::from(argument)].at(before.slots[usize::from(argument)]);
            match rep {
                Some(Rep::Int32) => {
                    let value = self.operand(Operand::register(argument), Rep::Int32, before)?;
                    let wide = code::sign_extended(self.builder, value);
                    self.edge(Edge::LineInteger, &[wide]);
                }
                Some(Rep::Float64) => {
                    let value = self.operand(Operand::register(argument), Rep::Float64, before)?;
                    self.edge(Edge::LineNumber, &[value]);
                }
                Some(Rep::Word) => {
                    let value = self.operand(Operand::register(argument), Rep::Word, before)?;
                    self.edge(Edge::LineString, &[value]);
                }
                other => return Err(format!("console.log of a {other:?}")),
            }
        }
        self.edge(Edge::LineEnd, &[]);
        Ok(true)
    }

    /// Calls the support object's `edge` with `arguments`: its results.
    pub(super) fn edge(&mut self, edge: Edge, arguments: &[ir::Value]) -> Vec<ir::Value> {
        let abi = self.module.edge_abi(edge);
        let reference = self.import(edge.index(), abi);
        code::call(self.builder, reference, arguments)
    }
}

/// The program constant an operand names, where it names one.
fn constant_of(operand: Operand) -> Option<usize> {
    (operand.kind() == Some(quench_runtime::bytecode::OperandKind::Constant))
        .then(|| usize::from(operand.payload()))
}

/// The host value a register holds at each instruction that defines one, as the path of names it is read by from
/// the host realm (`console`, `console.log`): the build holds it whole, it emits nothing, and a call of it is the
/// support object's edge. `None` where the instruction defines no host value.
pub(super) fn host_paths(
    program: &quench_runtime::ResidualProgram,
    code: &[WideInstruction],
) -> Vec<Option<Vec<String>>> {
    let mut held: Vec<Option<Vec<String>>> = Vec::new();
    let mut at_pc = vec![None; code.len()];
    for (pc, &instruction) in code.iter().enumerate() {
        let Some(register) = instruction.defined_register() else {
            continue;
        };
        let register = usize::from(register);
        if held.len() <= register {
            held.resize(register + 1, None);
        }
        let name = |atom: u32| {
            program
                .atoms
                .get(atom as usize)
                .map(|name| name.to_string())
        };
        let path = if quench_runtime::staged::meaning::loads_name(instruction) {
            name(instruction.atom_index())
                .filter(|name| HOST_ROOTS.contains(&name.as_str()))
                .map(|name| vec![name])
        } else if instruction.op().immediate_role()
            == quench_runtime::bytecode::ImmediateRole::FieldLookup
        {
            match instruction.field_lookup() {
                Some(quench_runtime::bytecode::FieldLookup::Atom { atom, base, .. }) => held
                    .get(usize::from(base.0))
                    .cloned()
                    .flatten()
                    .and_then(|mut path| {
                        path.push(name(atom)?);
                        Some(path)
                    }),
                _ => None,
            }
        } else if let Some(site) = staged::Invocation::of(instruction, DecodeContext::of(program)) {
            // A call of a host function defines what the edge returns: `undefined`, which no later step reads.
            match site.callee {
                Callee::Register(callee)
                    if held.get(usize::from(callee)).cloned().flatten().is_some() =>
                {
                    Some(vec![HOST_RESULT.to_owned()])
                }
                _ => None,
            }
        } else {
            None
        };
        held[register] = path.clone();
        at_pc[pc] = path;
    }
    at_pc
}

/// The path of what a host call defines: `undefined`, held whole.
pub(super) const HOST_RESULT: &str = "(host result)";

/// The host realm's names the build holds whole.
const HOST_ROOTS: [&str; 1] = ["console"];

