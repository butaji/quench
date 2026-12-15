//! Structured labels resolve to the shared residual's jump targets. This is
//! lowering state, not an executable Wasm IR or a second interpreter stack.

use crate::wasm::unsupported::WasmUnsupported;
use super::*;
use crate::staged::wasm_emit;
use wasmparser::{BlockType, Catch, TryTable};

#[path = "control/branch.rs"]
mod branch;
#[path = "control/exception.rs"]
mod exception;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Reachability {
    Live,
    Dead,
}

enum Kind {
    Function,
    Block,
    Loop { head: usize },
    If(IfArm),
    Try(TryRegion),
    LegacyTry(LegacyTry),
}

struct TryRegion {
    start: usize,
    slot: u16,
    catches: Vec<Catch>,
}

struct LegacyTry {
    slot: u16,
    arm: LegacyArm,
}

enum LegacyArm {
    Body { start: usize },
    Catch { next: Option<usize> },
}

fn catch_parts(catch: Catch) -> (Option<u32>, u32, bool) {
    match catch {
        Catch::One { tag, label } => (Some(tag), label, false),
        Catch::OneRef { tag, label } => (Some(tag), label, true),
        Catch::All { label } => (None, label, false),
        Catch::AllRef { label } => (None, label, true),
    }
}

enum IfArm {
    Then { false_jump: Option<usize> },
    Else,
}

/// An i32 branch condition: a register, or a comparison fused into the jump.
#[derive(Clone, Copy)]
pub(super) enum Condition {
    Value(Register),
    Comparison(I32BinaryOperator, Register, Register),
    /// A comparison with a constant that fits the jump's signed field.
    ConstantComparison(I32BinaryOperator, Register, i16),
    Zero(Register),
}

/// A branch label resolved against the current operand stack.
#[derive(Clone, Copy)]
struct BranchTarget {
    index: usize,
    base: Register,
    arity: u16,
    head: Option<usize>,
    values: Register,
}

pub(super) struct Control {
    kind: Kind,
    base: Register,
    params: u16,
    results: u16,
    saved_inputs: Option<Register>,
    delegation: Option<Delegation>,
    entered: Reachability,
    exits: Vec<usize>,
}

// Forward references owned by the lexical destination, discarded after lowering.
// The original exception is written directly into this destination's frame slot.
struct Delegation {
    slot: u16,
    jumps: Vec<usize>,
}

impl Control {
    /// The function's operand stack starts above its prologue binding registers.
    pub(super) fn function(base: Register, results: u16) -> Self {
        Self {
            kind: Kind::Function,
            base,
            params: 0,
            results,
            saved_inputs: None,
            delegation: None,
            entered: Reachability::Live,
            exits: Vec::new(),
        }
    }
}

impl Lowering<'_> {
    pub(super) fn control_operator(&mut self, operator: &Operator<'_>) -> Result<bool, Diagnostic> {
        Ok(self.exception_operator(operator)?
            || self.scope_operator(operator)?
            || self.branch_operator(operator)?
            || self.straight_line_operator(operator)?)
    }

    fn exception_operator(&mut self, operator: &Operator<'_>) -> Result<bool, Diagnostic> {
        match operator {
            Operator::TryTable { try_table } => self.begin_try(try_table)?,
            Operator::Try { blockty } => self.begin_legacy_try(*blockty)?,
            Operator::Catch { tag_index } => self.legacy_catch(Some(*tag_index))?,
            Operator::CatchAll => self.legacy_catch(None)?,
            Operator::Rethrow { relative_depth } => self.legacy_rethrow(*relative_depth)?,
            Operator::Delegate { relative_depth } => self.legacy_delegate(*relative_depth)?,
            Operator::Throw { tag_index } => self.throw_tag(*tag_index)?,
            Operator::ThrowRef => self.throw_exception_ref()?,
            _ => return Ok(false),
        }
        Ok(true)
    }

    fn begin_legacy_try(&mut self, blockty: BlockType) -> Result<(), Diagnostic> {
        let slot = self.exception_slot()?;
        self.begin(
            Kind::LegacyTry(LegacyTry {
                slot,
                arm: LegacyArm::Body {
                    start: self.code.len(),
                },
            }),
            blockty,
        )
    }

    fn throw_exception_ref(&mut self) -> Result<(), Diagnostic> {
        if self.path == Reachability::Live {
            let exception = self.pop()?;
            self.emit_emission(wasm_emit::throw_ref(exception))?;
            self.make_dead();
        }
        Ok(())
    }

    fn scope_operator(&mut self, operator: &Operator<'_>) -> Result<bool, Diagnostic> {
        match *operator {
            Operator::Block { blockty } => self.begin(Kind::Block, blockty)?,
            Operator::Loop { blockty } => self.begin(
                Kind::Loop {
                    head: self.code.len(),
                },
                blockty,
            )?,
            Operator::If { blockty } => self.begin_if(blockty)?,
            Operator::Else => self.else_arm()?,
            Operator::End => self.end()?,
            _ => return Ok(false),
        }
        Ok(true)
    }

    fn begin_if(&mut self, blockty: BlockType) -> Result<(), Diagnostic> {
        let condition = if self.path == Reachability::Live {
            Some(self.pop_condition()?)
        } else {
            None
        };
        self.materialize_aliases()?;
        self.begin(Kind::If(IfArm::Then { false_jump: None }), blockty)?;
        let false_jump = condition
            .map(|condition| self.jump_on(condition, false))
            .transpose()?;
        self.controls.last_mut().unwrap().kind = Kind::If(IfArm::Then { false_jump });
        Ok(())
    }

    fn branch_operator(&mut self, operator: &Operator<'_>) -> Result<bool, Diagnostic> {
        match operator {
            Operator::Br { relative_depth } => {
                if self.path == Reachability::Live {
                    self.branch(*relative_depth)?;
                    self.make_dead();
                }
            }
            Operator::BrIf { relative_depth } => {
                if self.path == Reachability::Live {
                    let condition = self.pop_condition()?;
                    self.materialize_aliases()?;
                    self.branch_if(*relative_depth, condition)?;
                }
            }
            Operator::BrOnNull { relative_depth } | Operator::BrOnNonNull { relative_depth } => {
                self.branch_on_null(operator, *relative_depth)?
            }
            Operator::BrTable { targets } => {
                if self.path == Reachability::Live {
                    let index = self.pop()?;
                    self.materialize_aliases()?;
                    self.branch_table(index, targets)?;
                    self.make_dead();
                }
            }
            Operator::Return => {
                if self.path == Reachability::Live {
                    self.branch((self.controls.len() - 1) as u32)?;
                    self.make_dead();
                }
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// Branches on a reference's nullness, carrying the reference down the path that keeps it.
    fn branch_on_null(
        &mut self,
        operator: &Operator<'_>,
        relative_depth: u32,
    ) -> Result<(), Diagnostic> {
        if self.path == Reachability::Live {
            let reference = self.pop()?;
            let without_reference = self.depth;
            // Reserve the reference while allocating the null-test scratch slot.
            self.push()?;
            let condition = self.push()?;
            self.depth = without_reference;
            self.emit_emission(wasm_emit::ref_is_null(condition, reference))?;
            let carry_reference = matches!(operator, Operator::BrOnNonNull { .. });
            if carry_reference {
                self.emit_emission(wasm_emit::i32_unary(
                    condition,
                    condition,
                    I32UnaryOperator::EqualZero,
                ))?;
                self.push()?;
            }
            self.branch_if(relative_depth, Condition::Value(condition))?;
            self.depth = without_reference;
            if !carry_reference {
                self.push()?;
            }
        }
        Ok(())
    }

    fn straight_line_operator(&mut self, operator: &Operator<'_>) -> Result<bool, Diagnostic> {
        match operator {
            Operator::Unreachable => {
                if self.path == Reachability::Live {
                    self.emit_emission(wasm_emit::unreachable())?;
                    self.make_dead();
                }
            }
            Operator::Select | Operator::TypedSelect { .. } => self.select_value()?,
            _ => return Ok(false),
        }
        Ok(true)
    }

    fn select_value(&mut self) -> Result<(), Diagnostic> {
        if self.path == Reachability::Live {
            let condition = self.pop()?;
            let right = self.pop()?;
            let left = self.pop()?;
            let result = self.push()?;
            self.emit_emission(wasm_emit::select(result, left, right, condition))?;
            self.produced(result);
        }
        Ok(())
    }

    fn block_arity(&self, block_type: BlockType) -> Result<(u16, u16), Diagnostic> {
        Ok(match block_type {
            BlockType::Empty => (0, 0),
            BlockType::Type(_) => (0, 1),
            BlockType::FuncType(index) => {
                let signature = self
                    .signatures
                    .declarations
                    .function_shape(self.name, index as usize)?;
                let count = |n| {
                    u16::try_from(n)
                        .map_err(|_| self.control_error(WasmUnsupported::BlockArityOverflow))
                };
                (
                    count(signature.params().len())?,
                    count(signature.results().len())?,
                )
            }
        })
    }

    fn begin(&mut self, kind: Kind, block_type: BlockType) -> Result<(), Diagnostic> {
        let (params, results) = self.block_arity(block_type)?;
        let base = if self.path == Reachability::Live {
            self.depth
                .checked_sub(params)
                .filter(|base| *base >= self.control_base().raw())
                .ok_or_else(|| self.control_error(WasmUnsupported::MissingBlockParameters))?
        } else {
            self.depth
        };
        let input_end = base
            .checked_add(params)
            .ok_or_else(|| self.control_error(WasmUnsupported::BlockArityOverflow))?;
        let result_end = base
            .checked_add(results)
            .ok_or_else(|| self.control_error(WasmUnsupported::BlockArityOverflow))?;
        if input_end.max(result_end) > crate::bytecode::REGISTER_MASK + 1 {
            return Err(self.control_error(WasmUnsupported::BlockArityOverflow));
        }
        // Then and else consume the same input values, even when then rewrites
        // their operand registers. Hidden frame locals preserve those inputs.
        let saved_inputs = if matches!(kind, Kind::If(_)) && params != 0 {
            self.save_if_inputs(Register::from_raw(base), params)?
        } else {
            None
        };
        self.depth = input_end;
        self.registers = self.registers.max(input_end.max(result_end));
        self.controls.push(Control {
            kind,
            base: Register::from_raw(base),
            params,
            results,
            saved_inputs,
            delegation: None,
            entered: self.path,
            exits: Vec::new(),
        });
        Ok(())
    }

    /// Hidden frame locals keep an `if`'s inputs, which both arms consume.
    fn save_if_inputs(
        &mut self,
        base: Register,
        params: u16,
    ) -> Result<Option<Register>, Diagnostic> {
        if self.path != Reachability::Live {
            return Ok(None);
        }
        let first = self.temporary_base + self.temporary_locals;
        first
            .checked_add(params)
            .ok_or_else(|| self.control_error(WasmUnsupported::TooManyLocals))?;
        self.temporary_locals += params;
        for offset in 0..params {
            self.emit_emission(wasm_emit::store_local(base.offset(offset), first + offset))?;
        }
        Ok(Some(Register::from_raw(first)))
    }

    fn else_arm(&mut self) -> Result<(), Diagnostic> {
        // The frontend's validator (quench-wasm `decode`) proved that `else` closes an `if` arm.
        let control = self.controls.last().expect("validated: else inside an if");
        let Kind::If(IfArm::Then { false_jump }) = control.kind else {
            unreachable!("validated: else closes an if arm")
        };
        if self.path == Reachability::Live {
            let end = self.jump()?;
            self.controls.last_mut().unwrap().exits.push(end);
        }
        if let Some(false_jump) = false_jump {
            self.patch_jump(false_jump, self.code.len())?;
        }
        let control = self.controls.last_mut().unwrap();
        control.kind = Kind::If(IfArm::Else);
        self.depth = control.base.raw() + control.params;
        self.path = control.entered;
        let (base, params, saved_inputs) = (control.base, control.params, control.saved_inputs);
        if let Some(first) = saved_inputs {
            for offset in 0..params {
                self.emit_emission(wasm_emit::load_local(base.offset(offset), first.offset(offset).raw()))?;
            }
        }
        Ok(())
    }

    fn end(&mut self) -> Result<(), Diagnostic> {
        let current = self
            .controls
            .len()
            .checked_sub(1)
            .ok_or_else(|| self.control_error(WasmUnsupported::ExtraEnd))?;
        self.finish_delegation(current)?;
        let control = self
            .controls
            .pop()
            .ok_or_else(|| self.control_error(WasmUnsupported::ExtraEnd))?;
        let mut live = self.path == Reachability::Live || !control.exits.is_empty();
        if let Kind::If(IfArm::Then { false_jump }) = control.kind
            && let Some(false_jump) = false_jump
        {
            self.patch_jump(false_jump, self.code.len())?;
            live = true;
        }
        if let Kind::Try(ref region) = control.kind {
            self.finish_try(region, control.base)?;
        }
        if let Kind::LegacyTry(ref region) = control.kind {
            self.finish_legacy_try(region, control.base)?;
        }
        for &exit in &control.exits {
            self.patch_jump(exit, self.code.len())?;
        }
        self.depth = control.base.raw() + control.results;
        self.registers = self.registers.max(self.depth);
        self.path = if live {
            Reachability::Live
        } else {
            Reachability::Dead
        };
        if matches!(control.kind, Kind::Function) {
            self.return_function_results(&control)?;
        }
        Ok(())
    }

    /// The function's results leave through its return value: one register, or a bundle.
    fn return_function_results(&mut self, control: &Control) -> Result<(), Diagnostic> {
        if control.results == 0 {
            self.emit_emission(wasm_emit::load_constant(control.base, VOID_RESULT_CONSTANT))?;
        }
        let result = if usize::from(control.results) > SCALAR_RETURN_ARITY {
            let bundle = self.push()?;
            self.emit_emission(wasm_emit::make_array(bundle, control.results))?;
            // The bundle carries words, not Numbers: `MakeArray`'s double backing would read an
            // integral f64 back as an int32. A first store of the bundle itself, no Number,
            // makes the backing generic for good (`ArrayElements::make_mut`'s `KEEP_WIDE`), so
            // each result then keeps its representation (TOD-2765).
            self.emit_emission(wasm_emit::define_array_element(bundle, bundle, 0))?;
            for offset in 0..control.results {
                self.emit_emission(wasm_emit::define_array_element(
                    control.base.offset(offset),
                    bundle,
                    offset,
                ))?;
            }
            bundle
        } else {
            control.base
        };
        self.emit_emission(wasm_emit::return_value(result))
    }

    pub(super) fn control_base(&self) -> Register {
        self.controls.last().map_or(Register::from_raw(0), |control| control.base)
    }

    pub(super) fn make_dead(&mut self) {
        self.path = Reachability::Dead;
        self.depth = self.control_base().raw();
    }

    fn jump(&mut self) -> Result<usize, Diagnostic> {
        let pc = self.code.len();
        self.emit_emission(wasm_emit::jump())?;
        Ok(pc)
    }

    fn patch_jump(&mut self, pc: usize, target: usize) -> Result<(), Diagnostic> {
        let target =
            u32::try_from(target).map_err(|_| self.control_error(WasmUnsupported::JumpTargetTooLarge))?;
        if self.code[pc].is_wide() {
            let index = self.code[pc].wide_index();
            self.wide[index].set_jump_target(target);
        } else if !self.code[pc].try_set_jump_target(target) {
            let mut instruction = self.code[pc].as_wide();
            instruction.set_jump_target(target);
            let marker = Instr::wide(self.wide.len())
                .ok_or_else(|| self.control_error(WasmUnsupported::ResidualTooLarge))?;
            self.wide.push(instruction);
            self.code[pc] = marker;
        }
        Ok(())
    }
}
