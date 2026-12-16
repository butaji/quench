//! Host operations by name: the builder of each builtin, the name a registered operation has,
//! and the operations of internal bindings, found as the code runs.

use super::*;

/// The host operation that builds the builtin `key` names, if any.
pub(crate) fn builtin_operation(key: &str) -> Option<quench_runtime::HostFunctionId> {
    prefixed_operation("builtin:", key)
}

/// The name operation `id` is registered as.
pub fn operation_name(id: u32) -> &'static str {
    super::super::catalog::OPERATION_DESCRIPTORS
        .get(id as usize)
        .map_or("", |descriptor| descriptor.name)
}

/// The builder operations of every internal binding (`binding:NAME`).
pub fn binding_operations() -> impl Iterator<Item = quench_runtime::HostFunctionId> {
    super::super::catalog::OPERATION_DESCRIPTORS
        .iter()
        .enumerate()
        .filter(|(_, descriptor)| descriptor.name.starts_with("binding:"))
        .map(|(index, _)| quench_runtime::HostFunctionId(index as u32))
}

/// The host operation registered as `name`, found as the code runs: a call through it links
/// nothing, so the image keeps it only where something marks it.
pub(crate) fn named_operation(name: &str) -> Option<quench_runtime::HostFunctionId> {
    prefixed_operation("", name)
}

/// The host operation registered as `prefix` followed by `rest`, searched without building the
/// joined name.
fn prefixed_operation(prefix: &str, rest: &str) -> Option<quench_runtime::HostFunctionId> {
    let descriptors = super::super::catalog::OPERATION_DESCRIPTORS;
    let order = &super::super::operation_index::NAME_ORDER;
    let joined = || prefix.bytes().chain(rest.bytes());
    let first = order.partition_point(|&index| {
        descriptors[index as usize]
            .name
            .bytes()
            .cmp(joined())
            .is_lt()
    });
    let &index = order.get(first)?;
    descriptors[index as usize]
        .name
        .bytes()
        .eq(joined())
        .then_some(quench_runtime::HostFunctionId(index))
}

/// The builder operation of the builtin `specifier` names, if any (`aot::cli` keeps it).
pub fn builtin_operation_of(specifier: &str) -> Option<quench_runtime::HostFunctionId> {
    let module = BuiltinModule::from_specifier(specifier)?;
    module
        .cache_key()
        .or_else(|| module.uncached_key(specifier))
        .and_then(builtin_operation)
}
