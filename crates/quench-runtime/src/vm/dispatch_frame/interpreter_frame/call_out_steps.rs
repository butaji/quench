use super::*;

/// The value of template object step `step` for the frame `frame`: a template object is cached in that
/// frame's program and function, `CacheTemplate` storing its first operand and `LoadTemplate` reading it.
pub(super) fn template_object_value(
    vm: &mut Vm,
    frame: usize,
    step: LiteralStep,
    first: Option<Value>,
) -> Value {
    match step {
        LiteralStep::CacheTemplate { site } => {
            let first = first.expect("CacheTemplateObject names its template object");
            vm.cache_template_object(frame, site, first)
        }
        LiteralStep::LoadTemplate { site } => vm.load_template_object(frame, site),
        _ => unreachable!("{step:?} is no template object step"),
    }
}
