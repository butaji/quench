//! Part of the OSR loop analysis (split out of `osr_loop.rs`).

use super::*;
use quench_runtime::bitset::BitSet;

#[path = "admission/helpers.rs"]
mod helpers;
use helpers::*;

/// The arithmetic and comparison a region lowers, by the operator's tag.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Arithmetic {
    Float(NumberArithmetic),
    Int32(quench_runtime::vm::operations::NumberBitwise),
    Remainder,
}

pub(crate) fn arithmetic(instruction: WideInstruction, operator: u32) -> Option<Arithmetic> {
    if quench_runtime::staged::computes_binary(instruction.op())
        && operator == quench_runtime::vm::operations::REMAINDER
    {
        return Some(Arithmetic::Remainder);
    }
    if let Some(operation) = NumberArithmetic::from_js_instruction(instruction.op(), operator) {
        return Some(Arithmetic::Float(operation));
    }
    quench_runtime::vm::operations::NumberBitwise::from_js_instruction(instruction.op(), operator)
        .map(Arithmetic::Int32)
}

/// Fused numeric mask truthiness. Other arithmetic/heap truthiness stays on its
/// existing path; both operands must satisfy the region's Number guards.
pub(crate) fn bitwise_condition(instruction: WideInstruction) -> Option<NumberBitwise> {
    (quench_runtime::staged::compare_jump(instruction.op())).then_some(())?;
    NumberBitwise::from_operator(instruction.binary_operator_field())
        .filter(|operation| *operation == NumberBitwise::And)
}

pub(crate) fn number_comparison(
    instruction: WideInstruction,
) -> Option<quench_runtime::vm::operations::NumberRelation> {
    (quench_runtime::staged::computes_binary(instruction.op()))
        .then(|| {
            quench_runtime::vm::operations::NumberRelation::from_operator(
                instruction.binary_operator(),
            )
        })
        .flatten()
}

/// A unary operator a region lowers on a Number.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Unary {
    Number(NumberUnary),
    BitwiseNot,
}

pub(crate) fn unary(instruction: WideInstruction, operator: u32) -> Option<Unary> {
    if let Some(operation) = NumberUnary::from_js_instruction(instruction.op(), operator) {
        return Some(Unary::Number(operation));
    }
    (quench_runtime::staged::computes_unary(instruction.op())
        && operator == UnaryOperator::BitwiseNot as u32)
        .then_some(Unary::BitwiseNot)
}

/// What each register of a region holds: a scalar in a representation, or an indexed array whose
/// elements are held in `elements`, and whether the region stores into it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Role {
    Scalar(Representation),
    Array {
        elements: Representation,
        written: bool,
    },
}

impl Role {
    /// The role that holds both `self` and `other`, or `None` when no single role does. Only
    /// Float64 and Tagged elements join; a Tagged scalar widens an array, and an array joins a
    /// Tagged scalar's register as a Tagged array.
    pub(crate) fn join(self, other: Role) -> Option<Role> {
        use Representation::{Float64, Tagged};
        let boxed = |elements: Representation| matches!(elements, Float64 | Tagged);
        match (self, other) {
            (Role::Scalar(Float64), Role::Scalar(Float64)) => Some(self),
            (Role::Scalar(Tagged), Role::Scalar(Tagged)) => Some(self),
            (
                Role::Array {
                    elements: a,
                    written,
                },
                Role::Array {
                    elements: b,
                    written: more,
                },
            ) if boxed(a) && boxed(b) => Some(Role::Array {
                elements: a.max(b),
                written: written || more,
            }),
            (Role::Array { elements, written }, Role::Scalar(Tagged)) if boxed(elements) => {
                Some(Role::Array {
                    elements: Tagged,
                    written,
                })
            }
            (Role::Scalar(Tagged), Role::Array { written, .. }) => Some(Role::Array {
                elements: Tagged,
                written,
            }),
            _ => None,
        }
    }
}

pub(crate) struct Admission<'a> {
    pub(crate) constants: &'a [Value],
    /// The registers an allocation defines (`boxed`).
    pub(crate) boxed: std::collections::BTreeSet<Register>,
    pub(crate) roles: std::collections::BTreeMap<Register, Role>,
    pub(crate) captures: Vec<u16>,
    pub(crate) fields: Vec<FieldUse>,
    /// The Number constants the region reads, by constant index.
    pub(crate) numbers: Vec<Option<f64>>,
    /// The arrays registers hold that hold a field's value (`held_registers`), each with
    /// whether the region stores into it.
    pub(crate) field_arrays: std::collections::BTreeMap<Register, bool>,
}

impl Admission<'_> {
    /// Notes `register` as an indexed array: one a field read defines, else an entry array.
    pub(crate) fn array(&mut self, register: Register, written: bool) -> Option<()> {
        match self.field_arrays.get_mut(&register) {
            Some(stored) => {
                *stored |= written;
                Some(())
            }
            None => self.note(
                register,
                Role::Array {
                    elements: Representation::Float64,
                    written,
                },
            ),
        }
    }

    pub(crate) fn note(&mut self, register: Register, role: Role) -> Option<()> {
        let joined = match self.roles.get(&register).copied() {
            None => role,
            Some(old) => old.join(role)?,
        };
        self.roles.insert(register, joined);
        Some(())
    }

    /// A Number a register an allocation also defines holds boxed: the lane gives each of
    /// its values its own representation.
    pub(crate) fn number(&mut self, register: Register) -> Option<()> {
        if self.boxed.contains(&register) {
            return self.tagged(register);
        }
        self.note(register, Role::Scalar(Representation::Float64))
    }

    pub(crate) fn tagged(&mut self, register: Register) -> Option<()> {
        self.note(register, Role::Scalar(Representation::Tagged))
    }

    pub(crate) fn any_constant(&mut self, index: usize) -> Option<Value> {
        self.constants.get(index).copied()
    }

    pub(crate) fn constant(&mut self, index: usize) -> Option<f64> {
        let number = self.any_constant(index)?.as_number()?;
        self.numbers[index] = Some(number);
        Some(number)
    }

    /// Whether the operand names a Number the region reads: a register, noted as one, or a
    /// Number constant.
    pub(crate) fn source(&mut self, operand: Operand) -> Option<()> {
        match operand.kind()? {
            OperandKind::Register => self.number(operand.payload()),
            OperandKind::Constant => self.constant(usize::from(operand.payload())).map(|_| ()),
            OperandKind::Field | OperandKind::Local => None,
        }
    }

    /// The result register of an instruction whose result is only a register write.
    pub(crate) fn result(&mut self, instruction: WideInstruction) -> Option<Register> {
        (instruction.result_flags() == 0).then_some(())?;
        let register = instruction.result_register();
        self.number(register)?;
        Some(register)
    }
}

/// The region of the loop from `header` to its backward jump at `backedge`, when every
/// instruction in it is one the tier lowers.
/// Whether the span `start..=end` of a `len`-instruction function is one a region may take (`MAX_REGION_INSTRUCTIONS`).
pub(crate) fn check_region_span(
    len: usize,
    start: usize,
    end: usize,
    backedge: u32,
) -> Result<(), RegionAnalysisFailure> {
    if start > end || end >= len || end - start >= MAX_REGION_INSTRUCTIONS {
        return Err(RegionAnalysisFailure {
            reason: RegionRejection::RegionTooLarge,
            pc: backedge,
        });
    }
    Ok(())
}

#[path = "admission/tiers.rs"]
mod tiers;
use self::tiers::*;

#[path = "admission/register_roles.rs"]
mod register_roles;
pub(crate) use register_roles::admit_register_roles;

pub(crate) fn region(
    function: &Function,
    decoded: &[WideInstruction],
    constants: &[Value],
    sites: &[FieldSite],
    live: Option<&std::rc::Rc<quench_runtime::compile::liveness::RegisterMasks>>,
    header: u32,
    backedge: u32,
    method_calls: MethodCalls,
    native_call: &dyn Fn(usize) -> bool,
) -> Result<LoopRegion, RegionAnalysisFailure> {
    let (start, end) = (header as usize, backedge as usize);
    check_region_span(decoded.len(), start, end, backedge)?;
    let header_live = live.and_then(|live| live.get(start));
    let admitted = admit_region(
        decoded[start..=end].to_vec(),
        usize::from(function.registers),
        constants,
        sites,
        live.cloned(),
        header_live,
        header,
        &std::collections::BTreeSet::new(),
        method_calls,
        native_call,
    );
    // The BaseJIT tier proves each operand where its row reads it and needs no roles: its plan
    // lowers every instruction, so a loop the role analysis rejects is still its span wherever
    // b-jit runs: the default mode runs such a loop as b-jit runs it, never in the interpreter.
    base_tier_fallback(
        admitted,
        (decoded, start, end),
        (constants, live, header, backedge),
    )
}

/// The region of `instructions`, at PCs from `header`, of a function with `registers`
/// registers whose liveness by PC is `live` (`header_live` at the header); `objects` are
/// registers read as objects beyond those the instructions show, so tagged
/// (`tagged_registers`) and holding a field's value where they can (`held_registers`).
#[allow(clippy::too_many_arguments)]
// HAND-WRITTEN [branches per tier]
// Why: the u-jit lane lowering decides this instruction's meaning itself instead of projecting its staged row.
// Delete by: deleting the u-jit lane family whole; the residual (Emit over staged rows) and the b-jit stencils already cover every mode.
pub(crate) fn admit_region(
    instructions: Vec<WideInstruction>,
    registers: usize,
    constants: &[Value],
    sites: &[FieldSite],
    live: Option<std::rc::Rc<quench_runtime::compile::liveness::RegisterMasks>>,
    header_live: Option<RegisterSet>,
    header: u32,
    objects: &std::collections::BTreeSet<Register>,
    method_calls: MethodCalls,
    native_call: &dyn Fn(usize) -> bool,
) -> Result<LoopRegion, RegionAnalysisFailure> {
    let stencil_only = stencil_only_region(&instructions, header, method_calls, native_call)?;
    let roles = admit_roles(
        instructions,
        registers,
        constants,
        sites,
        live,
        header_live,
        header,
        objects,
        method_calls,
    );
    roles.map(|region| LoopRegion {
        stencil_only,
        ..region
    })
}

/// The region of the loop's roles: the register analysis's, else the renamed one (`admit_renamed_roles`).
#[allow(clippy::too_many_arguments)]
fn admit_roles(
    instructions: Vec<WideInstruction>,
    registers: usize,
    constants: &[Value],
    sites: &[FieldSite],
    live: Option<std::rc::Rc<quench_runtime::compile::liveness::RegisterMasks>>,
    header_live: Option<RegisterSet>,
    header: u32,
    objects: &std::collections::BTreeSet<Register>,
    method_calls: MethodCalls,
) -> Result<LoopRegion, RegionAnalysisFailure> {
    admit_register_roles(
        instructions.clone(),
        registers,
        constants,
        sites,
        live.clone(),
        header_live,
        header,
        objects,
        method_calls,
    )
    .or_else(|failure| {
        admit_renamed_roles(
            instructions,
            registers,
            constants,
            sites,
            live,
            header,
            objects,
            method_calls,
            failure,
        )
    })
}

/// The lifetime analysis's region where the register analysis rejects a loop by `failure`: a loop it admits on
/// value identities. A loop it refuses at a call is the inliner's (`is_call_boundary`).
#[allow(clippy::too_many_arguments)]
fn admit_renamed_roles(
    instructions: Vec<WideInstruction>,
    registers: usize,
    constants: &[Value],
    sites: &[FieldSite],
    live: Option<std::rc::Rc<quench_runtime::compile::liveness::RegisterMasks>>,
    header: u32,
    objects: &std::collections::BTreeSet<Register>,
    method_calls: MethodCalls,
    failure: RegionAnalysisFailure,
) -> Result<LoopRegion, RegionAnalysisFailure> {
    match lifetime::admit_lifetime_roles(
        instructions,
        registers,
        constants,
        sites,
        live,
        header,
        objects,
        method_calls,
    ) {
        Some(Ok(region)) => Ok(region),
        Some(Err(renamed)) if renamed.is_call_boundary() => Err(renamed),
        _ => Err(failure),
    }
}

/// Whether every iteration of the loop from `header` leaves (at a call, a throw). Such a loop is still a
/// region where the stencil tier runs: BaseJIT lowers each instruction (`base_region::steps`), and Cranelift
/// never compiles it (`stencil_only`). Refused when the stencil tier does not run.
fn stencil_only_region(
    instructions: &[WideInstruction],
    header: u32,
    method_calls: MethodCalls,
    native_call: &dyn Fn(usize) -> bool,
) -> Result<bool, RegionAnalysisFailure> {
    let leaves = false
        .then(|| {
            iteration::iterates_natively(instructions, header, method_calls, native_call).err()
        })
        .flatten();
    if let Some(offset) = leaves
        && !crate::compiled::admission::tier_runs(&[crate::compiled::admission::Tier::Base])
    {
        return Err(RegionAnalysisFailure::at(
            RegionRejection::UnsupportedInstruction(instructions[offset].op() as u16),
            header,
            offset,
        ));
    }
    Ok(leaves.is_some())
}

/// The region offsets a jump lands on; a jump out of the region lands on none of them.
pub(crate) fn block_starts(instructions: &[WideInstruction], header: u32) -> BitSet {
    let mut starts = BitSet::new(instructions.len());
    for instruction in instructions
        .iter()
        .filter(|instruction| instruction.op().control_flow_layout().jumps())
    {
        let offset = (instruction.jump_target() as usize).wrapping_sub(header as usize);
        starts.checked_insert(offset);
    }
    starts
}

/// Whether an access of `register` is reached by a definition that makes it no array: `None`
/// where the region defines it nowhere, else the offset of such a definition, if any. Only the
/// definitions that reach an access matter: a register a later statement reuses for a number is
/// no array there. An access reached by a definition earlier in its own straight-line code is
/// reached by that one alone; any other access by every definition.
pub(crate) fn redefinition(
    instructions: &[WideInstruction],
    register: Register,
    block_starts: &BitSet,
) -> Option<Option<usize>> {
    let definitions: Vec<usize> = instructions
        .iter()
        .enumerate()
        .filter(|(_, instruction)| native_definition(**instruction) == Some(register))
        .map(|(offset, _)| offset)
        .collect();
    if definitions.is_empty() {
        return None;
    }
    let reaching = reaching_definitions(instructions, register, &definitions, block_starts);
    Some(reaching.iter().find(|offset| {
        let instruction = instructions[*offset];
        !instruction.op().carries_boxed_value()
    }))
}

/// The registers the region indexes that it defines (other than one holding a field's value at
/// every read, `paths`): they hold no entry array, each access reading the array it holds then
/// (`LoopRegion::dynamic_arrays`). Every definition reaching an access reads an element, field,
/// capture or environment local, or moves one, whose value stays tagged; any other but an exit's
/// is refused.
pub(crate) fn dynamic_arrays(
    instructions: &[WideInstruction],
    paths: &std::collections::BTreeMap<Register, FieldPath>,
    header: u32,
) -> Result<std::collections::BTreeSet<Register>, RegionAnalysisFailure> {
    let mut dynamic_arrays = std::collections::BTreeSet::new();
    let block_starts = block_starts(instructions, header);
    for register in instructions
        .iter()
        .filter(|instruction| quench_runtime::staged::indexes_receiver(instruction.op()))
        .filter_map(|instruction| object_reads(*instruction))
        .filter(|register| !paths.contains_key(register))
        .collect::<std::collections::BTreeSet<_>>()
    {
        match redefinition(instructions, register, &block_starts) {
            None => continue,
            Some(Some(offset)) => {
                return Err(RegionAnalysisFailure::at(
                    RegionRejection::ArrayRedefined,
                    header,
                    offset,
                ));
            }
            Some(None) => {}
        }
        dynamic_arrays.insert(register);
    }
    Ok(dynamic_arrays)
}
