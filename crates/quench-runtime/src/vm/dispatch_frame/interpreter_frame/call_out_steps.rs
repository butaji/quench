use super::*;
use crate::staged::OperandValues;

/// Whether the frame answers `operation` itself: the name reads and writes, `typeof`, for-in steps, operators,
/// the async iterator and the template objects. Any other call-out is left to the VM's own call path.
pub(super) fn answered_by_frame(operation: &CallOut) -> bool {
    matches!(
        operation,
        CallOut::LoadName { .. }
            | CallOut::GlobalTypeof { .. }
            | CallOut::GlobalWrite { .. }
            | CallOut::ForInNext { .. }
            | CallOut::Binary { .. }
            | CallOut::Equality { .. }
            | CallOut::PropertyKey { .. }
            | CallOut::Decide { .. }
            | CallOut::DecideOperand { .. }
            | CallOut::ToNumeric { .. }
            | CallOut::IncDec { .. }
            | CallOut::Unary { .. }
            | CallOut::StoreField { .. }
            | CallOut::StoreElement { .. }
            | CallOut::Protocol {
                step: crate::staged::Protocol::Value(
                    crate::staged::protocol_values::ValueStep::GetAsyncIterator
                ) | crate::staged::Protocol::Literal(
                    crate::staged::protocol_literals::LiteralStep::CacheTemplate { .. }
                        | crate::staged::protocol_literals::LiteralStep::LoadTemplate { .. }
                ),
                ..
            }
    )
}

/// The value of template object step `step` for the frame `frame`: a template object is cached in that
/// frame's program and function, `CacheTemplate` storing its first operand and `LoadTemplate` reading it.
pub(super) fn template_object_value(
    vm: &mut Vm,
    frame: usize,
    step: LiteralStep,
    first: Option<Value>,
) -> Value {
    let (program, function) = (
        vm.call_stack.frames[frame].program,
        vm.call_stack.frames[frame].function,
    );
    match step {
        LiteralStep::CacheTemplate { site } => {
            let first = first.expect("CacheTemplateObject names its template object");
            *vm.core
                .realm
                .template_objects
                .entry((program, function, site))
                .or_insert(first)
        }
        LiteralStep::LoadTemplate { site } => vm
            .realm
            .template_objects
            .get(&(program, function, site))
            .copied()
            .unwrap_or(Value::UNDEFINED),
        _ => unreachable!("{step:?} is no template object step"),
    }
}

/// The operands of `operation` read in the running frame `site`, and the first error a read raised.
pub(super) fn read_call_out_operands(
    vm: &mut Vm,
    program: &ResidualProgram,
    site: CallSite,
    operation: &CallOut,
) -> (OperandValues<Value>, Option<JsError>) {
    let mut failure = None;
    let operands = operation
        .operands()
        .read(&program.method_arguments, |operand| {
            match vm.call_out_operand(program, site.owner, operand) {
                Ok(value) => value,
                Err(error) => {
                    failure.get_or_insert(error);
                    Value::UNDEFINED
                }
            }
        });
    (operands, failure)
}
