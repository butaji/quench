//! Lane helper records of the compiled tiers: the native lane helpers' signature and the nullish comparison they fold.

use super::*;

// Test counters the compiled tiers' helpers bump, which the tier modules share (`use super::*`).
#[cfg(test)]
thread_local! {
    pub(crate) static FIELD_WRITE_ADMISSIONS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    pub(crate) static FIELD_HELPER_CALLS: std::cell::Cell<[usize; 2]> = const { std::cell::Cell::new([0; 2]) };
    pub(crate) static FUNCTION_BINDING_CALLS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    pub(crate) static CALL_BUDGET_READS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    pub(crate) static FIELD_VALUE_FORWARDS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    pub(crate) static FIELD_FORWARD_SITE: std::cell::Cell<Option<(u16, usize)>> = const { std::cell::Cell::new(None) };
    pub(crate) static LOOP_INT32_READ_SITE: std::cell::Cell<Option<(u16, usize)>> = const { std::cell::Cell::new(None) };
    pub(crate) static LOOP_INT32_PHIS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    pub(crate) static LOOP_SLOT_STORES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    pub(crate) static PACKED_RANGE_PROOFS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    pub(crate) static PACKED_RANGE_SITE: std::cell::Cell<Option<(u16, usize)>> = const { std::cell::Cell::new(None) };
    pub(crate) static INT32_PROJECTION_REUSES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// An object's atom table is the data symbol after its narrow table.

pub(crate) fn native_lane_helpers_signature(
    isa: &dyn cranelift_codegen::isa::TargetIsa,
) -> ir::Signature {
    call_signature::word_signature(isa.default_call_conv(), 0, 1, isa.pointer_type())
}

#[derive(Clone, Copy)]
pub(super) struct NullishComparison {
    pub(super) source: Register,
    pub(super) expected: Value,
    pub(super) strict: bool,
    pub(super) negated: bool,
}

/// Resolve the constant operand and equality denotation before execution.
pub(super) fn nullish_comparison(
    constants: &[quench_runtime::bytecode::Constant],
    instruction: WideInstruction,
    register_type: impl Fn(Register) -> typed_ir::Type,
) -> Option<NullishComparison> {
    if !meaning_compiled::is_jump_binary_false(instruction) {
        return None;
    }
    let nullish = |operand: Operand| {
        let ty = facts::operand_type(constants, operand, &register_type);
        if ty == typed_ir::Type::language(quench_runtime::ValueType::Null) {
            Some(Value::NULL)
        } else if ty == typed_ir::Type::language(quench_runtime::ValueType::Undefined) {
            Some(Value::UNDEFINED)
        } else {
            None
        }
    };
    let (left, right) = (instruction.operand_b(), instruction.operand_c());
    let (expected, source) = nullish(left)
        .zip(right.register_index())
        .or_else(|| nullish(right).zip(left.register_index()))?;
    let (strict, negated) =
        quench_runtime::vm::operations::equality_operator(instruction.binary_operator_field())?;
    Some(NullishComparison {
        source,
        expected,
        strict,
        negated,
    })
}

/// What the online division may fold as Stable facts of one VM, and where the code learns
/// that one changed (`typed_ir::BindingTime::Stable`).
#[derive(Clone, Copy)]
pub(crate) struct OnlineFacts<'a> {
    /// The names method caches hold now.
    pub(crate) method_cache_atoms: &'a quench_runtime::vm::method_cache::AtomBits,
    /// The address of the code's invalidation word (`code_dependencies::Invalidation`).
    pub(crate) invalidation: usize,
    /// The program's constants as the VM made and roots them (`Vm::active_constant`).
    pub(crate) constants: &'a [Value],
    /// What the VM proved of a constructor's `instanceof` (`Vm::instanceof_fact`), by its identity.
    pub(crate) instanceofs:
        &'a dyn Fn(Value) -> Option<quench_runtime::code_dependencies::InstanceofFact>,
    /// Whether code may hold an object's exact shape past a call (`Vm::shape_is_stable`).
    pub(crate) shape_stable: &'a dyn Fn(u32) -> bool,
    /// The naming a cache site recorded for a `SetFunctionName`'s atom and the word of the name's string
    /// (`Vm::native_function_name`), whose staged row names a function; `None` where none may be held.
    pub(crate) names: Option<
        &'a dyn Fn(u16, Atom) -> Option<(quench_runtime::staged::add_plan::Transition, u64)>,
    >,
    /// The own member of a constant-marked object that the VM holds for `atom` (`Vm::own_constant_of`):
    /// a read of it folds under an identity guard and a dependency on the object's exact shape.
    pub(crate) own_constant: &'a dyn Fn(Atom) -> Option<OwnConstant>,
    /// The root constant a capture read at a PC takes (`FactTables::root_constant`): a written-once root
    /// binding's function, with the program whose root it is; `None` where none may be held.
    pub(crate) root_constant:
        &'a dyn Fn(usize) -> Option<(quench_runtime::vm::program_store::ProgramId, Value)>,
}
