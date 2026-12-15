mod immediates;
mod named_fields;
use super::ResidualProgram;
use super::control_flow::{Algebra, fold};
use super::instruction::WideInstruction;
use super::{FieldLayout, ImmediateLayout, InstructionField, Operand};
use crate::bytecode::OperandRef;
use immediates::write_scalar_immediate;
use named_fields::write_named_field;
use std::fmt::{self, Write};

/// The pc-labelled listing of one function's code slots, as the disassembly algebra.
#[derive(Default)]
struct Listing(String);

impl Algebra for Listing {
    type Out = String;

    fn instr(&mut self, pc: usize, instruction: WideInstruction) {
        let _ = write!(self.0, "  {pc:04} ");
        let _ = write_instruction(&mut self.0, instruction);
        let _ = writeln!(self.0);
    }

    fn undecodable(&mut self, pc: usize) {
        let _ = writeln!(self.0, "  {pc:04} <invalid wide instruction>");
    }

    fn finish(self) -> String {
        self.0
    }
}

impl ResidualProgram {
    pub fn disassemble(&self) -> String {
        let mut output = String::new();
        self.compile_released();
        for (id, function) in self.functions.iter().enumerate() {
            let name = function
                .name
                .map(|atom| self.atoms[atom.index()].as_ref())
                .unwrap_or("<anonymous>");
            let _ = writeln!(
                output,
                "function {id} {name} params={} locals={} registers={} dispatch={:?}",
                function.params, function.locals, function.registers, function.dispatch
            );
            output.push_str(&fold(function, Listing::default()));
        }
        for (id, site) in self.superinstructions.iter().enumerate() {
            let _ = writeln!(output, "superinstruction {id}");
            for instruction in site.wide {
                let _ = write!(output, "  ");
                let _ = write_instruction(&mut output, instruction);
                let _ = writeln!(output);
            }
        }
        output
    }
}

fn write_instruction(output: &mut String, instruction: WideInstruction) -> fmt::Result {
    write!(output, "{:?}", instruction.op())?;
    write_result(output, instruction)?;
    for &field in InstructionField::ALL {
        write_field(output, instruction, field)?;
    }
    write_immediate(output, instruction)
}

fn write_result(output: &mut String, instruction: WideInstruction) -> fmt::Result {
    if !instruction.op().has_result_register() {
        return Ok(());
    }
    write!(output, " result={}", instruction.result_register().raw())?;
    if instruction.returns_from_frame() {
        write!(output, " return")?;
    }
    if instruction.writes_current_this() {
        write!(output, " set-this")?;
    }
    if instruction.writes_numeric_local() {
        write!(output, " numeric-local")?;
    }
    Ok(())
}

fn write_field(
    output: &mut String,
    instruction: WideInstruction,
    field: InstructionField,
) -> fmt::Result {
    let layout = instruction.op().field_layout(field);
    if skip_field(layout) {
        return Ok(());
    }
    match layout {
        FieldLayout::Register
        | FieldLayout::RegisterWindowBase
        | FieldLayout::LoopWindowBase
        | FieldLayout::RegisterCount
        | FieldLayout::ResultRegister
        | FieldLayout::WriteRegister
        | FieldLayout::ReadWriteRegister
        | FieldLayout::OptionalRegister
        | FieldLayout::OptionalReadRegister
        | FieldLayout::FunctionIndex
        | FieldLayout::ElementCount
        | FieldLayout::SignedConstant
        | FieldLayout::WasmPayloadType
        | FieldLayout::CacheSiteIndex
        | FieldLayout::StaticOffset
        | FieldLayout::WideIndexChunk
        | FieldLayout::BooleanFlag => write_scalar_field(output, instruction, field, layout),
        FieldLayout::Operand | FieldLayout::NumericIndexOperand => {
            write_operand_field(output, instruction, field)
        }
        FieldLayout::BinaryOperator | FieldLayout::NumericLocalTarget => {
            write_operator_field(output, instruction, layout)
        }
        FieldLayout::Unused
        | FieldLayout::NumericLocalStoreMarker
        | FieldLayout::ConstructArguments
        | FieldLayout::FieldBase
        | FieldLayout::FieldLookupCacheSiteIndex => Ok(()),
    }
}

/// Writes the binary operator or the numeric local update target of an instruction.
fn write_operator_field(
    output: &mut String,
    instruction: WideInstruction,
    layout: FieldLayout,
) -> fmt::Result {
    if layout == FieldLayout::BinaryOperator {
        return write!(output, " operator={}", instruction.binary_operator_field());
    }
    write!(
        output,
        " local-update={:?}",
        instruction.numeric_local_store_target()
    )
}

fn skip_field(layout: FieldLayout) -> bool {
    matches!(
        layout,
        FieldLayout::Unused
            | FieldLayout::NumericLocalStoreMarker
            | FieldLayout::FieldBase
            | FieldLayout::FieldLookupCacheSiteIndex
    ) || layout == FieldLayout::ResultRegister
}

fn write_scalar_field(
    output: &mut String,
    instruction: WideInstruction,
    field: InstructionField,
    layout: FieldLayout,
) -> fmt::Result {
    if layout.is_register_field() {
        return write!(
            output,
            " {}={}",
            field_name(field),
            instruction.field_value(field)
        );
    }
    match (field, layout) {
        (
            InstructionField::B,
            FieldLayout::OptionalRegister | FieldLayout::OptionalReadRegister,
        ) => {
            write!(output, " b={:?}", instruction.optional_register_b())
        }
        (InstructionField::B, FieldLayout::FunctionIndex) => {
            write!(output, " b=function:{}", instruction.known_function_index())
        }
        (InstructionField::B, FieldLayout::ElementCount) => {
            write!(output, " elements={}", instruction.element_count())
        }
        (InstructionField::C, FieldLayout::CacheSiteIndex) => {
            write!(output, " cache={}", instruction.cache_site_index())
        }
        (InstructionField::C, FieldLayout::StaticOffset) => {
            write!(
                output,
                " offset={}",
                instruction.field_value(InstructionField::C)
            )
        }
        _ => write_named_field(output, instruction, field, layout),
    }
}

fn write_operand_field(
    output: &mut String,
    instruction: WideInstruction,
    field: InstructionField,
) -> fmt::Result {
    match field {
        InstructionField::B => write!(output, " b={}", DisplayOperand(instruction.operand_b())),
        InstructionField::C => write!(output, " c={}", DisplayOperand(instruction.operand_c())),
        InstructionField::A => Ok(()),
    }
}

fn write_immediate(output: &mut String, instruction: WideInstruction) -> fmt::Result {
    match instruction.op().immediate_layout() {
        ImmediateLayout::CaptureDepthAndSlot => write!(
            output,
            " capture={}:{}",
            instruction.capture_depth(),
            instruction.capture_slot()
        ),
        ImmediateLayout::CallWindow
        | ImmediateLayout::CallWindowWithEvalFlags
        | ImmediateLayout::SingleArgumentCallWindowWithEvalFlags => {
            let window = instruction.call_window();
            write!(output, " args={}+{}", window.base.raw(), window.count)?;
            if instruction.op().is_call_with_eval_flags() {
                write!(
                    output,
                    " direct-eval={} parameter-eval={}",
                    instruction.direct_eval(),
                    instruction.parameter_eval()
                )?;
            }
            Ok(())
        }
        ImmediateLayout::ConstructCountAndFlags => {
            write!(output, " construct={:?}", instruction.construct_arguments())?;
            write!(output, " super={}", instruction.is_super_construct())
        }
        ImmediateLayout::RegisterPair => {
            let (first, second) = instruction.register_pair();
            write!(output, " registers={},{}", first.raw(), second.raw())
        }
        ImmediateLayout::Scalar => write_scalar_immediate(output, instruction),
    }
}

fn field_name(field: InstructionField) -> &'static str {
    match field {
        InstructionField::A => "a",
        InstructionField::B => "b",
        InstructionField::C => "c",
    }
}

struct DisplayOperand(Operand);

impl fmt::Display for DisplayOperand {
    fn fmt(&self, output: &mut fmt::Formatter<'_>) -> fmt::Result {
        let operand = self.0;
        match operand.decode() {
            Some(OperandRef::Register(register)) => write!(output, "r{}", register.raw()),
            Some(OperandRef::Constant(index)) => write!(output, "constant:{index}"),
            Some(OperandRef::Field(index)) => write!(output, "field:{index}"),
            Some(OperandRef::Local(slot)) => write!(output, "local:{slot}"),
            None => write!(output, "invalid:{}", operand.0),
        }
    }
}

impl WideInstruction {
    /// The instruction as `QUENCH_TRACE=bytecode` prints it (the lane plan's column).
    pub fn text(self) -> String {
        let mut output = String::new();
        let _ = write_instruction(&mut output, self);
        output
    }
}
