use super::*;

/// The value of template object step `step` for the frame `frame`: a template object is cached in that
/// frame's program and function, `CacheTemplate` storing its first operand and `LoadTemplate` reading it.
pub(super) fn template_object_value(
    vm: &mut Vm,
    frame: usize,
    step: LiteralStep,
    first: Option<Value>,
) -> Value {
    let (program, function) = (vm.frames[frame].program, vm.frames[frame].function);
    match step {
        LiteralStep::CacheTemplate { site } => {
            let first = first.expect("CacheTemplateObject names its template object");
            *vm.realm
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
