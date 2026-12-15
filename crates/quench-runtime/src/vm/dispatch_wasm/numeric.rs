//! The Wasm numeric steps of the shared vocabulary: an operator on scalar operands, read from
//! their registers, computed on the interpreter's stage, then written or jumped on.

use super::*;
use crate::staged::machine::Machine as _;
use crate::staged::wasm_float::Float;
use crate::staged::wasm_operation::Form;
use crate::bytecode::Register;

impl Vm {
    /// The word a register value of type `ty` gives a staged Wasm stage: a raw register holds
    /// it, a boxed slot decodes to it. An f64 operator that reads a NaN only as a NaN takes the
    /// slot's bits as they are (`float_bits64`).
    fn wasm_word(
        &self,
        value: Value,
        ty: crate::WasmType,
        raw: bool,
        nan_agnostic: bool,
    ) -> Result<u64, JsError> {
        if raw {
            return Ok(value.to_bits());
        }
        Ok(match ty {
            crate::WasmType::I32 => match value.as_int() {
                Some(bits) => u64::from(bits as u32),
                None => {
                    let crate::WasmValue::I32(bits) =
                        self.decode_wasm_value_slow(value, ty, None)?
                    else {
                        unreachable!("decoded i32 operand")
                    };
                    u64::from(bits as u32)
                }
            },
            crate::WasmType::I64 => self.wasm_i64_operand(value)? as u64,
            crate::WasmType::F32 => u64::from(self.wasm_f32_operand(value)?.to_bits()),
            crate::WasmType::F64 if nan_agnostic => value.float_bits64(),
            crate::WasmType::F64 => self.wasm_f64_operand(value)?.to_bits(),
            _ => unreachable!("numeric Wasm operand type"),
        })
    }

    /// The register value of a stage word of type `ty`: raw registers hold it as is, boxed
    /// slots encode it.
    fn encode_wasm_word(&mut self, raw: bool, ty: crate::WasmType, word: u64) -> Value {
        let value = crate::WasmValue::from_bits(ty, word);
        if raw {
            self.encode_raw_wasm_value(value)
        } else {
            self.encode_wasm_value(value)
        }
    }

    /// One Wasm numeric step (`WasmOperation`) on the interpreter's stage: the staged rules
    /// the Wasm tier lowers (`vm/compiled/wasm_stage.rs`), run over `ConcreteWasm`. Operands are
    /// read, traps leave, and the result is written or jumped on, in that order.
    pub(super) fn wasm_numeric_step(
        &mut self,
        p: &ResidualProgram,
        f: usize,
        i: WideInstruction,
        pc: &mut usize,
        operation: WasmOperation,
    ) -> Result<(), JsError> {
        let raw = WasmOperation::is_raw(i.op());
        let nan_agnostic = numeric_nan_agnostic(operation);
        let (left_register, _) = operation.reads(i);
        let left = self.wasm_word(
            self.read(f, Register::from_raw(left_register)),
            operation.operand_type(),
            raw,
            nan_agnostic,
        )?;
        let value = self.wasm_numeric_value(f, i, operation, left)?;
        if operation.writes() {
            let result = self.encode_wasm_word(raw, operation.result_type(), value);
            self.write(f, i.result_register(), result);
        }
        if operation.jumps() {
            self.wasm_jump(p, f, i, pc, value != 0);
        }
        Ok(())
    }

    /// The value a numeric operation computes from the read `left` and the operand its form names.
    fn wasm_numeric_value(
        &mut self,
        f: usize,
        i: WideInstruction,
        operation: WasmOperation,
        left: u64,
    ) -> Result<u64, JsError> {
        let raw = WasmOperation::is_raw(i.op());
        let nan_agnostic = numeric_nan_agnostic(operation);
        let mut stage = ConcreteWasm;
        Ok(match operation {
            WasmOperation::FloatBinary { operator, float } => {
                let right = self.wasm_float_right(f, i, float, raw, nan_agnostic)?;
                float_binary(&mut stage, operator, float, left, right)
            }
            WasmOperation::FloatUnary { operator, float } => {
                stage.operate_float_unary(operator, float, left)
            }
            WasmOperation::Convert { operator } => {
                convert(&mut stage, operator, left).map_err(JsError::wasm_trap_error)?
            }
            WasmOperation::Binary {
                operator,
                width,
                form,
            } => {
                let right = self.wasm_binary_right(f, i, &mut stage, raw, width, form)?;
                integer_binary(&mut stage, operator, width, left, right)
                    .map_err(JsError::wasm_trap_error)?
            }
            WasmOperation::Unary { operator, width } => stage.operate_unary(operator, width, left),
            WasmOperation::BitField => wasm_bit_field(&mut stage, i, left),
            WasmOperation::Test { nonzero: true } => left,
            WasmOperation::Test { nonzero: false } => {
                stage.operate_unary(Unary::EqualZero, Width::I32, left)
            }
            WasmOperation::AddBranch => wasm_add_branch(&mut stage, i, left),
        })
    }

    /// The right operand of a float binary operation: the register its form names, as a word of
    /// the operand's type.
    fn wasm_float_right(
        &self,
        f: usize,
        i: WideInstruction,
        float: Float,
        raw: bool,
        nan_agnostic: bool,
    ) -> Result<u64, JsError> {
        self.wasm_word(self.read(f, i.register_c()), float.ty(), raw, nan_agnostic)
    }

    /// The right operand of an integer binary operation: the constant its form gives, or the
    /// register it names, read as a word of the operation's width.
    fn wasm_binary_right(
        &mut self,
        f: usize,
        i: WideInstruction,
        stage: &mut ConcreteWasm,
        raw: bool,
        width: Width,
        form: Form,
    ) -> Result<u64, JsError> {
        Ok(match form.right(i) {
            Operand::Constant(value) => stage.constant(width, value),
            Operand::Register(register) => {
                self.wasm_word(self.read(f, Register::from_raw(register)), width.ty(), raw, false)?
            }
        })
    }
}

/// Whether a numeric operation's float operator is NaN-agnostic: it reads a NaN only as a NaN.
fn numeric_nan_agnostic(operation: WasmOperation) -> bool {
    match operation {
        WasmOperation::FloatBinary { operator, .. } => operator.nan_agnostic(),
        WasmOperation::FloatUnary { operator, .. } => operator.nan_agnostic(),
        _ => false,
    }
}

/// The bit-field extract `(left >> c) & imm` on i32.
fn wasm_bit_field(stage: &mut ConcreteWasm, i: WideInstruction, left: u64) -> u64 {
    let shift = stage.constant(Width::I32, i64::from(i.c() as i16));
    let shifted = stage.operate(Binary::ShiftRightUnsigned, Width::I32, left, shift);
    let mask = stage.constant(Width::I32, i64::from(i.imm() as i32));
    stage.operate(Binary::And, Width::I32, shifted, mask)
}

/// The sum `left + c` on i32, which jumps where it is nonzero.
fn wasm_add_branch(stage: &mut ConcreteWasm, i: WideInstruction, left: u64) -> u64 {
    let addend = stage.constant(Width::I32, i64::from(i.c() as i16));
    stage.operate(Binary::Add, Width::I32, left, addend)
}
